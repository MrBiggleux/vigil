//! Windows side of the identity card: version resource, Authenticode
//! signature (embedded or through a catalog) and installed programs.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Cryptography::Catalog::{
    CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
    CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
    CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext, CATALOG_INFO,
};
use windows_sys::Win32::Security::Cryptography::{
    CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE,
};
use windows_sys::Win32::Security::WinTrust::{
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_CATALOG_INFO, WINTRUST_DATA, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_CATALOG, WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE,
    WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    FILE_SHARE_READ, OPEN_EXISTING,
};

use super::{
    classify, match_installed, ExeFacts, InstalledProgram, PathEnv, SignState, Signature,
    VersionInfo,
};

const TRUST_E_NOSIGNATURE: i32 = 0x800B0100_u32 as i32;
const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B0003_u32 as i32;
const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B0001_u32 as i32;
const TRUST_E_BAD_DIGEST: i32 = 0x80096010_u32 as i32;
const CRYPT_E_SECURITY_SETTINGS: i32 = 0x80092026_u32 as i32;
const DRIVE_REMOVABLE: u32 = 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn read_facts(path: &str) -> ExeFacts {
    let env = PathEnv::current();
    let removable = drive_is_removable(path);
    let installed = installed_programs();
    ExeFacts {
        path: path.to_owned(),
        version: version_info(path),
        signature: signature(path),
        location: classify(path, &env, removable),
        installed: match_installed(path, &installed).cloned(),
    }
}

fn drive_is_removable(path: &str) -> bool {
    let root: String = path.chars().take(3).collect();
    if root.len() != 3 || !root.ends_with(":\\") {
        return false;
    }
    let w = wide(&root);
    // SAFETY: NUL-terminated root path.
    unsafe { GetDriveTypeW(w.as_ptr()) == DRIVE_REMOVABLE }
}

// ---------- version resource ----------

fn version_info(path: &str) -> VersionInfo {
    let w = wide(path);
    let mut handle = 0u32;
    // SAFETY: NUL-terminated path; the buffer is sized by the first call.
    unsafe {
        let size = GetFileVersionInfoSizeW(w.as_ptr(), &mut handle);
        if size == 0 {
            return VersionInfo::default();
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(w.as_ptr(), 0, size, buf.as_mut_ptr() as *mut c_void) == 0 {
            return VersionInfo::default();
        }
        // The first language/codepage pair, else US English / Unicode.
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let translation = wide("\\VarFileInfo\\Translation");
        let lang = if VerQueryValueW(
            buf.as_ptr() as *const c_void,
            translation.as_ptr(),
            &mut ptr,
            &mut len,
        ) != 0
            && len >= 4
        {
            let pair = ptr as *const u16;
            format!("{:04x}{:04x}", *pair, *pair.add(1))
        } else {
            "040904b0".to_owned()
        };
        let read = |name: &str| -> Option<String> {
            let key = wide(&format!("\\StringFileInfo\\{lang}\\{name}"));
            let mut p: *mut c_void = std::ptr::null_mut();
            let mut n = 0u32;
            if VerQueryValueW(buf.as_ptr() as *const c_void, key.as_ptr(), &mut p, &mut n) == 0
                || n == 0
            {
                return None;
            }
            let slice = std::slice::from_raw_parts(p as *const u16, n as usize);
            let end = slice.iter().position(|c| *c == 0).unwrap_or(slice.len());
            let s = String::from_utf16_lossy(&slice[..end]).trim().to_owned();
            (!s.is_empty()).then_some(s)
        };
        VersionInfo {
            description: read("FileDescription"),
            product: read("ProductName"),
            company: read("CompanyName"),
            version: read("FileVersion").or_else(|| read("ProductVersion")),
            original_name: read("OriginalFilename"),
        }
    }
}

// ---------- Authenticode ----------

fn signature(path: &str) -> Signature {
    match verify(path, None) {
        Verified::Signed(signer) => Signature {
            state: SignState::Signed,
            signer,
            catalog: false,
        },
        Verified::Invalid => Signature {
            state: SignState::Invalid,
            signer: None,
            catalog: false,
        },
        Verified::Unknown => Signature::default(),
        // No embedded signature: Windows' own files are signed through catalogs.
        Verified::NoSignature => match catalog_of(path) {
            Some(cat) => match verify(path, Some(&cat)) {
                Verified::Signed(signer) => Signature {
                    state: SignState::Signed,
                    signer,
                    catalog: true,
                },
                Verified::Invalid => Signature {
                    state: SignState::Invalid,
                    signer: None,
                    catalog: true,
                },
                _ => Signature {
                    state: SignState::Unsigned,
                    signer: None,
                    catalog: false,
                },
            },
            None => Signature {
                state: SignState::Unsigned,
                signer: None,
                catalog: false,
            },
        },
    }
}

enum Verified {
    Signed(Option<String>),
    NoSignature,
    Invalid,
    Unknown,
}

struct Catalog {
    file: Vec<u16>,
    tag: Vec<u16>,
}

/// One WinVerifyTrust call: the file itself, or the file as a member of a catalog.
fn verify(path: &str, catalog: Option<&Catalog>) -> Verified {
    let file_w = wide(path);
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: file_w.as_ptr(),
        ..Default::default()
    };
    let mut cat_info = WINTRUST_CATALOG_INFO {
        cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    match catalog {
        None => {
            data.dwUnionChoice = WTD_CHOICE_FILE;
            data.Anonymous.pFile = &mut file_info;
        }
        Some(cat) => {
            cat_info.pcwszCatalogFilePath = cat.file.as_ptr();
            cat_info.pcwszMemberTag = cat.tag.as_ptr();
            cat_info.pcwszMemberFilePath = file_w.as_ptr();
            data.dwUnionChoice = WTD_CHOICE_CATALOG;
            data.Anonymous.pCatalog = &mut cat_info;
        }
    }
    // SAFETY: every pointer refers to locals alive until the close call below.
    unsafe {
        let status = WinVerifyTrust(
            INVALID_HANDLE_VALUE as _,
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut c_void,
        );
        let signer = if status == 0 {
            signer_name(data.hWVTStateData)
        } else {
            None
        };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            INVALID_HANDLE_VALUE as _,
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut c_void,
        );
        match status {
            0 => Verified::Signed(signer),
            TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN => {
                Verified::NoSignature
            }
            TRUST_E_BAD_DIGEST => Verified::Invalid,
            // Expired, untrusted root, explicitly distrusted, policy…: present but
            // not trusted. Reported as "unknown" rather than "tampered".
            CRYPT_E_SECURITY_SETTINGS => Verified::Unknown,
            _ => Verified::Unknown,
        }
    }
}

/// The signer's display name, from the state WinVerifyTrust left open.
unsafe fn signer_name(state: HANDLE) -> Option<String> {
    let prov = WTHelperProvDataFromStateData(state);
    if prov.is_null() {
        return None;
    }
    let sgnr = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
    if sgnr.is_null() || (*sgnr).csCertChain == 0 || (*sgnr).pasCertChain.is_null() {
        return None;
    }
    let cert = (*(*sgnr).pasCertChain).pCert;
    if cert.is_null() {
        return None;
    }
    let mut buf = [0u16; 256];
    let n = CertGetNameStringW(
        cert,
        CERT_NAME_SIMPLE_DISPLAY_TYPE,
        0,
        std::ptr::null(),
        buf.as_mut_ptr(),
        buf.len() as u32,
    );
    (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
}

/// The Windows catalog listing this file's hash, if any.
fn catalog_of(path: &str) -> Option<Catalog> {
    let w = wide(path);
    let sha256 = wide("SHA256");
    // SAFETY: handles are checked and released; buffers are sized by the API.
    unsafe {
        let file = CreateFileW(
            w.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if file == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut admin: isize = 0;
        if CryptCATAdminAcquireContext2(
            &mut admin,
            std::ptr::null(),
            sha256.as_ptr(),
            std::ptr::null(),
            0,
        ) == 0
        {
            CloseHandle(file);
            return None;
        }
        let mut size = 0u32;
        CryptCATAdminCalcHashFromFileHandle2(admin, file, &mut size, std::ptr::null_mut(), 0);
        let mut hash = vec![0u8; size as usize];
        let ok = size > 0
            && CryptCATAdminCalcHashFromFileHandle2(admin, file, &mut size, hash.as_mut_ptr(), 0)
                != 0;
        CloseHandle(file);
        let mut result = None;
        if ok {
            let cat = CryptCATAdminEnumCatalogFromHash(
                admin,
                hash.as_ptr(),
                size,
                0,
                std::ptr::null_mut(),
            );
            if cat != 0 {
                let mut info = CATALOG_INFO {
                    cbStruct: size_of::<CATALOG_INFO>() as u32,
                    wszCatalogFile: [0; 260],
                };
                if CryptCATCatalogInfoFromContext(cat, &mut info, 0) != 0 {
                    let end = info
                        .wszCatalogFile
                        .iter()
                        .position(|c| *c == 0)
                        .unwrap_or(260);
                    let mut file = info.wszCatalogFile[..end].to_vec();
                    file.push(0);
                    // The member tag is the hash in uppercase hex.
                    let tag: String = hash.iter().map(|b| format!("{b:02X}")).collect();
                    result = Some(Catalog {
                        file,
                        tag: wide(&tag),
                    });
                }
                CryptCATAdminReleaseCatalogContext(admin, cat, 0);
            }
        }
        CryptCATAdminReleaseContext(admin, 0);
        result
    }
}

// ---------- installed programs ----------

type ProgramCache = Mutex<(Option<Instant>, Vec<(InstalledProgram, String)>)>;

/// Uninstall entries with an install folder, read at most once a minute.
fn installed_programs() -> Vec<(InstalledProgram, String)> {
    static CACHE: OnceLock<ProgramCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new((None, Vec::new())));
    let Ok(mut c) = cache.lock() else {
        return Vec::new();
    };
    if c.0.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
        c.1 = read_uninstall_keys();
        c.0 = Some(Instant::now());
    }
    c.1.clone()
}

fn read_uninstall_keys() -> Vec<(InstalledProgram, String)> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    const PATHS: &[&str] = &[
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let mut out = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let root = RegKey::predef(hive);
        for path in PATHS {
            let Ok(key) = root.open_subkey(path) else {
                continue;
            };
            for name in key.enum_keys().flatten() {
                let Ok(entry) = key.open_subkey(&name) else {
                    continue;
                };
                let Ok(display) = entry.get_value::<String, _>("DisplayName") else {
                    continue;
                };
                let location = entry
                    .get_value::<String, _>("InstallLocation")
                    .ok()
                    .filter(|l| !l.trim().is_empty())
                    .or_else(|| {
                        // Some installers only give the icon: use its folder.
                        entry
                            .get_value::<String, _>("DisplayIcon")
                            .ok()
                            .and_then(|i| {
                                let i = i.split(',').next()?.trim().trim_matches('"').to_owned();
                                std::path::Path::new(&i)
                                    .parent()
                                    .map(|p| p.to_string_lossy().into_owned())
                            })
                    });
                if let Some(location) = location {
                    out.push((
                        InstalledProgram {
                            name: display,
                            publisher: entry
                                .get_value::<String, _>("Publisher")
                                .ok()
                                .filter(|p| !p.is_empty()),
                        },
                        location.trim().trim_matches('"').to_owned(),
                    ));
                }
            }
        }
    }
    out
}
