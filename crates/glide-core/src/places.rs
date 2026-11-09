//! The sidebar: favourite folders and drives.

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
    /// Icon id for the UI: home, desktop, documents, downloads, pictures, music, videos, drive, cloud.
    pub icon: &'static str,
}

/// Well-known folders that exist on this machine.
pub fn quick_access() -> Vec<Place> {
    let candidates = [
        ("Home", dirs::home_dir(), "home"),
        ("Desktop", dirs::desktop_dir(), "desktop"),
        ("Documents", dirs::document_dir(), "documents"),
        ("Downloads", dirs::download_dir(), "downloads"),
        ("Pictures", dirs::picture_dir(), "pictures"),
        ("Music", dirs::audio_dir(), "music"),
        ("Videos", dirs::video_dir(), "videos"),
    ];
    candidates
        .into_iter()
        .filter_map(|(name, path, icon)| {
            path.filter(|p| p.is_dir()).map(|path| Place {
                name: name.into(),
                path,
                icon,
            })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct Drive {
    pub label: String,
    pub path: PathBuf,
    pub total: u64,
    pub free: u64,
}

/// Mounted drives. Space figures may be 0 when unknown (e.g. empty card reader).
#[cfg(windows)]
pub fn drives() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| {
            let letter = (b'A' + i) as char;
            let root = format!("{letter}:\\");
            let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
            let (mut free, mut total) = (0u64, 0u64);
            // SAFETY: valid NUL-terminated path and out-pointers.
            unsafe {
                GetDiskFreeSpaceExW(wide.as_ptr(), std::ptr::null_mut(), &mut total, &mut free)
            };
            Drive {
                label: format!("{letter}:"),
                path: PathBuf::from(root),
                total,
                free,
            }
        })
        .collect()
}

#[cfg(not(windows))]
pub fn drives() -> Vec<Drive> {
    vec![Drive {
        label: "/".into(),
        path: PathBuf::from("/"),
        total: 0,
        free: 0,
    }]
}

/// Where a new window opens.
pub fn start_folder() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }))
}

/// Explorer's "Show hidden files" and "Hide protected operating system files"
/// settings, so Glide matches what the user already chose in Windows.
#[cfg(windows)]
pub fn system_visibility() -> crate::listing::Visibility {
    use winreg::enums::HKEY_CURRENT_USER;
    let key = winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced")
        .ok();
    let read = |name: &str| key.as_ref().and_then(|k| k.get_value::<u32, _>(name).ok());
    crate::listing::Visibility {
        hidden: read("Hidden") == Some(1),
        protected: read("ShowSuperHidden") == Some(1),
    }
}

#[cfg(not(windows))]
pub fn system_visibility() -> crate::listing::Visibility {
    crate::listing::Visibility {
        hidden: false,
        protected: false,
    }
}

/// Cloud storage folders synced to this machine: OneDrive (personal and work),
/// Google Drive, Dropbox, iCloud Drive. Each appears once, in that order.
pub fn cloud_places() -> Vec<Place> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();

    #[cfg(windows)]
    {
        // Every signed-in OneDrive account, with the name OneDrive shows.
        use winreg::enums::HKEY_CURRENT_USER;
        if let Ok(accounts) = winreg::RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\OneDrive\\Accounts")
        {
            for name in accounts.enum_keys().flatten() {
                let Ok(acc) = accounts.open_subkey(&name) else {
                    continue;
                };
                let Ok(folder) = acc.get_value::<String, _>("UserFolder") else {
                    continue;
                };
                let label = if name == "Personal" {
                    "OneDrive".to_owned()
                } else {
                    acc.get_value::<String, _>("DisplayName")
                        .ok()
                        .filter(|d| !d.is_empty())
                        .map(|d| format!("OneDrive – {d}"))
                        .unwrap_or_else(|| "OneDrive (work)".into())
                };
                found.push((label, PathBuf::from(folder)));
            }
        }
        for (var, label) in [
            ("OneDriveConsumer", "OneDrive"),
            ("OneDriveCommercial", "OneDrive (work)"),
            ("OneDrive", "OneDrive"),
        ] {
            if let Some(v) = std::env::var_os(var) {
                found.push((label.into(), PathBuf::from(v)));
            }
        }
        // Google Drive for desktop mounts a virtual drive ("G:\My Drive").
        for letter in 'D'..='Z' {
            let p = PathBuf::from(format!("{letter}:\\My Drive"));
            if p.is_dir() {
                found.push(("Google Drive".into(), p));
                break;
            }
        }
    }

    if let Some(home) = dirs::home_dir() {
        for (name, label) in [
            ("OneDrive", "OneDrive"),
            ("Google Drive", "Google Drive"),
            ("My Drive", "Google Drive"),
            ("Dropbox", "Dropbox"),
            ("iCloudDrive", "iCloud Drive"),
        ] {
            found.push((label.into(), home.join(name)));
        }
        // macOS File Provider folders (OneDrive, Google Drive, Dropbox, Box…).
        if let Ok(rd) = std::fs::read_dir(home.join("Library/CloudStorage")) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let label = name
                    .split('-')
                    .next()
                    .unwrap_or(&name)
                    .replace("GoogleDrive", "Google Drive");
                found.push((label, e.path()));
            }
        }
        found.push((
            "iCloud Drive".into(),
            home.join("Library/Mobile Documents/com~apple~CloudDocs"),
        ));
    }

    let mut out: Vec<Place> = Vec::new();
    for (name, path) in found {
        if !path.is_dir() {
            continue;
        }
        let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if out
            .iter()
            .any(|p| std::fs::canonicalize(&p.path).unwrap_or_else(|_| p.path.clone()) == canon)
        {
            continue;
        }
        out.push(Place {
            name,
            path,
            icon: "cloud",
        });
    }
    out
}

/// Where Glide keeps its settings (`%APPDATA%\Glide`, `~/.config/glide`).
pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(if cfg!(windows) { "Glide" } else { "glide" }))
}
