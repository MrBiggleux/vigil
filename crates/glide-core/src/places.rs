//! The sidebar: favourite folders and drives.

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Place {
    pub name: String,
    pub path: PathBuf,
    /// Icon id for the UI: home, desktop, documents, downloads, pictures, music, videos, drive.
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
