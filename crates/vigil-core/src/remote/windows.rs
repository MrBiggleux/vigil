//! Remote access on Windows: the sessions (WTS) and the tools' logs. Nothing
//! here needs administrator rights.

use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use windows_sys::Win32::System::RemoteDesktop::{
    WTSActive, WTSClientAddress, WTSClientName, WTSClientProtocolType, WTSDomainName,
    WTSEnumerateSessionsW, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName,
    WTS_CLIENT_ADDRESS, WTS_CURRENT_SERVER_HANDLE, WTS_INFO_CLASS, WTS_SESSION_INFOW,
};

use super::{Logs, WinSession};
use crate::health::windows::wevtutil;

/// The Windows sessions, with their protocol and client.
pub fn sessions() -> Vec<WinSession> {
    let mut out = Vec::new();
    let mut info: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: WTS allocates the array; it is freed below with WTSFreeMemory.
    let ok =
        unsafe { WTSEnumerateSessionsW(WTS_CURRENT_SERVER_HANDLE, 0, 1, &mut info, &mut count) };
    if ok == 0 || info.is_null() {
        return out;
    }
    // SAFETY: `count` entries were written at `info`.
    let list = unsafe { std::slice::from_raw_parts(info, count as usize) };
    for s in list {
        let id = s.SessionId;
        let protocol = query(id, WTSClientProtocolType)
            .and_then(|b| b.get(..2).map(|v| u16::from_le_bytes([v[0], v[1]])))
            .unwrap_or(0);
        out.push(WinSession {
            id,
            user: query_text(id, WTSUserName).unwrap_or_default(),
            domain: query_text(id, WTSDomainName).unwrap_or_default(),
            rdp: protocol == 2,
            active: s.State == WTSActive,
            client_address: query(id, WTSClientAddress).and_then(|b| address(&b)),
            client_name: query_text(id, WTSClientName).filter(|n| !n.is_empty()),
        });
    }
    // SAFETY: allocated by WTSEnumerateSessionsW.
    unsafe { WTSFreeMemory(info.cast()) };
    out
}

/// One piece of a session's information, as bytes.
fn query(id: u32, class: WTS_INFO_CLASS) -> Option<Vec<u8>> {
    let mut buffer: windows_sys::core::PWSTR = std::ptr::null_mut();
    let mut bytes = 0u32;
    // SAFETY: WTS allocates the buffer; copied, then freed.
    let ok = unsafe {
        WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            id,
            class,
            &mut buffer,
            &mut bytes,
        )
    };
    if ok == 0 || buffer.is_null() {
        return None;
    }
    // SAFETY: `bytes` bytes were written at `buffer`.
    let v = unsafe { std::slice::from_raw_parts(buffer as *const u8, bytes as usize) }.to_vec();
    // SAFETY: allocated by WTSQuerySessionInformationW.
    unsafe { WTSFreeMemory(buffer.cast()) };
    Some(v)
}

fn query_text(id: u32, class: WTS_INFO_CLASS) -> Option<String> {
    let b = query(id, class)?;
    let wide: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|c| *c != 0)
        .collect();
    Some(String::from_utf16_lossy(&wide))
}

/// WTS_CLIENT_ADDRESS → "192.168.1.20" (IPv4) or the IPv6 address.
fn address(b: &[u8]) -> Option<String> {
    if b.len() < std::mem::size_of::<WTS_CLIENT_ADDRESS>() {
        return None;
    }
    let family = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let a = &b[4..];
    match family {
        // AF_INET: the address is at offset 2 of the array.
        2 if a[2..6].iter().any(|x| *x != 0) => {
            Some(format!("{}.{}.{}.{}", a[2], a[3], a[4], a[5]))
        }
        // AF_INET6.
        23 => {
            let words: Vec<String> = a[..16]
                .chunks_exact(2)
                .map(|w| format!("{:x}", u16::from_be_bytes([w[0], w[1]])))
                .collect();
            Some(words.join(":"))
        }
        _ => None,
    }
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

fn teamviewer_files() -> Vec<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(|v| env_dir(v))
        .map(|d| d.join("TeamViewer").join("Connections_incoming.txt"))
        .fold(Vec::new(), |mut acc, p| {
            if !acc.contains(&p) {
                acc.push(p);
            }
            acc
        })
}

fn anydesk_files() -> Vec<PathBuf> {
    ["ProgramData", "APPDATA"]
        .iter()
        .filter_map(|v| env_dir(v))
        .map(|d| d.join("AnyDesk").join("connection_trace.txt"))
        .collect()
}

/// The existing files' text, joined (`None` when none exists).
fn read_all(files: &[PathBuf]) -> Option<String> {
    let texts: Vec<String> = files
        .iter()
        .filter_map(|f| std::fs::read(f).ok())
        .map(|b| decode(&b))
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n"))
}

/// The logs are UTF-8, or UTF-16 with a byte order mark.
fn decode(b: &[u8]) -> String {
    if b.len() >= 2 && b[0] == 0xFF && b[1] == 0xFE {
        let wide: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&wide)
    } else {
        String::from_utf8_lossy(b).into_owned()
    }
}

pub fn logs() -> Logs {
    Logs {
        teamviewer: read_all(&teamviewer_files()),
        anydesk: read_all(&anydesk_files()),
        rdp: wevtutil(
            "Microsoft-Windows-TerminalServices-LocalSessionManager/Operational",
            &format!(
                "*[System[(EventID=21 or EventID=23 or EventID=24 or EventID=25) and TimeCreated[timediff(@SystemTime) <= {}]]]",
                31 * 86_400_000u64
            ),
            1000,
            false,
        ),
    }
}

pub fn logs_changed_ms() -> u64 {
    teamviewer_files()
        .iter()
        .chain(anydesk_files().iter())
        .filter_map(|f| std::fs::metadata(f).ok()?.modified().ok())
        .filter_map(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .max()
        .unwrap_or(0)
}
