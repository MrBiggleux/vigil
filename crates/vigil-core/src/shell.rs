//! Taskbar watchdog: brings the Windows shell back when it vanished.
//!
//! An installer that replaces a file Explorer has loaded (a shell extension:
//! TortoiseGit's overlays, 7-Zip's context menu…) closes Explorer through the
//! Restart Manager first. Run interactively, it restarts it afterwards. Run
//! silently, it may not, or may restart it from its elevated process: an
//! elevated Explorer never becomes the taskbar. The user is left without
//! taskbar or Start menu, with an Explorer process that only opens folders.
//!
//! The decision rules (`Watchdog`) are pure and tested; the Windows calls
//! (`taskbar_present`, `restart_explorer`) are thin.

use std::collections::VecDeque;

/// Missing this long before acting: Explorer restarting on its own (after a
/// crash, or an installer doing it properly) takes a few seconds.
pub const GRACE_MS: u64 = 15_000;
/// Shorter right after an update run by Vigil: it is the likely cause.
pub const GRACE_AFTER_INSTALL_MS: u64 = 6_000;
/// Time left to a restart before trying again.
pub const RETRY_AFTER_MS: u64 = 60_000;
/// At most this many restarts per `WINDOW_MS`, then the user is told what to do.
pub const MAX_ATTEMPTS: usize = 3;
pub const WINDOW_MS: u64 = 30 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// Restart Explorer; the taskbar has been missing for this long.
    Restart {
        missing_for_ms: u64,
    },
    /// Restarts didn't bring it back: tell the user how to do it by hand (once).
    GiveUp,
}

#[derive(Debug, Default)]
pub struct Watchdog {
    /// The taskbar was seen at least once: never act in a session without one
    /// (another shell, a kiosk, a remote app session, logon still in progress).
    seen: bool,
    missing_since: Option<u64>,
    last_attempt: Option<u64>,
    attempts: VecDeque<u64>,
    gave_up: bool,
}

impl Watchdog {
    pub fn observe(&mut self, now_ms: u64, present: bool, recent_install: bool) -> Action {
        if present {
            self.seen = true;
            self.missing_since = None;
            self.gave_up = false;
            return Action::Nothing;
        }
        if !self.seen {
            return Action::Nothing;
        }
        let since = *self.missing_since.get_or_insert(now_ms);
        let missing_for_ms = now_ms.saturating_sub(since);
        let grace = if recent_install {
            GRACE_AFTER_INSTALL_MS
        } else {
            GRACE_MS
        };
        if missing_for_ms < grace {
            return Action::Nothing;
        }
        if self
            .last_attempt
            .is_some_and(|t| now_ms.saturating_sub(t) < RETRY_AFTER_MS)
        {
            return Action::Nothing;
        }
        while self
            .attempts
            .front()
            .is_some_and(|t| now_ms.saturating_sub(*t) > WINDOW_MS)
        {
            self.attempts.pop_front();
        }
        if self.attempts.len() >= MAX_ATTEMPTS {
            if self.gave_up {
                return Action::Nothing;
            }
            self.gave_up = true;
            return Action::GiveUp;
        }
        self.attempts.push_back(now_ms);
        self.last_attempt = Some(now_ms);
        Action::Restart { missing_for_ms }
    }
}

/// What a restart did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Restart {
    /// Explorer processes of this session that were closed (none of them was
    /// the taskbar, since there is none).
    pub closed: usize,
    /// Ones Windows refused to close: usually an Explorer started with
    /// administrator rights by an installer.
    pub refused: usize,
    pub started: bool,
}

/// Is the taskbar there? `None` where there is no such thing (not Windows).
#[cfg(windows)]
pub fn taskbar_present() -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    let class: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
    // SAFETY: a NUL-terminated class name and a null window name.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    Some(!hwnd.is_null())
}

#[cfg(not(windows))]
pub fn taskbar_present() -> Option<bool> {
    None
}

/// Closes this session's leftover Explorer processes and starts a fresh,
/// non-elevated one, which becomes the taskbar.
#[cfg(windows)]
pub fn restart_explorer() -> Restart {
    use std::process::{Command, Stdio};
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, TerminateProcess, PROCESS_TERMINATE,
    };

    let session = |pid: u32| {
        let mut id = u32::MAX;
        // SAFETY: plain out-parameter.
        (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
    };
    // SAFETY: no arguments.
    let mine = session(unsafe { GetCurrentProcessId() });

    let mut result = Restart::default();
    // Unreadable process list: skip the cleanup, still start a fresh Explorer.
    let mut sys = System::new().ok();
    if let Some(sys) = sys.as_mut() {
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
    }
    for (pid, p) in sys.iter().flat_map(|s| s.processes()) {
        let pid = pid.as_u32();
        if !p.name().eq_ignore_ascii_case("explorer.exe") || mine.is_none() || session(pid) != mine
        {
            continue;
        }
        // SAFETY: the handle is checked and closed.
        let closed = unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if h.is_null() {
                false
            } else {
                let ok = TerminateProcess(h, 1) != 0;
                CloseHandle(h);
                ok
            }
        };
        if closed {
            result.closed += 1;
        } else {
            result.refused += 1;
        }
    }

    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let explorer = format!(r"{windir}\explorer.exe");
    let mut cmd = if is_elevated() {
        // Started from an elevated Vigil, Explorer would be elevated too and
        // refuse to be the taskbar: drop the rights with runas' basic trust level.
        let mut c = Command::new(format!(r"{windir}\System32\runas.exe"));
        c.args(["/trustlevel:0x20000", &explorer]);
        c
    } else {
        Command::new(&explorer)
    };
    result.started = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok();
    result
}

#[cfg(not(windows))]
pub fn restart_explorer() -> Restart {
    Restart::default()
}

/// Is Vigil running with administrator rights?
#[cfg(windows)]
pub fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: the token handle is checked and closed; the buffer is sized.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut TOKEN_ELEVATION as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_grace_period() {
        let mut w = Watchdog::default();
        assert_eq!(w.observe(0, true, false), Action::Nothing);
        assert_eq!(w.observe(3_000, false, false), Action::Nothing);
        assert_eq!(w.observe(15_000, false, false), Action::Nothing);
        assert_eq!(
            w.observe(18_000, false, false),
            Action::Restart {
                missing_for_ms: 15_000
            }
        );
    }

    #[test]
    fn acts_sooner_after_an_install() {
        let mut w = Watchdog::default();
        w.observe(0, true, true);
        assert_eq!(w.observe(3_000, false, true), Action::Nothing);
        assert_eq!(
            w.observe(9_000, false, true),
            Action::Restart {
                missing_for_ms: 6_000
            }
        );
    }

    #[test]
    fn never_acts_without_having_seen_a_taskbar() {
        let mut w = Watchdog::default();
        for t in (0..600_000).step_by(3_000) {
            assert_eq!(w.observe(t, false, true), Action::Nothing);
        }
    }

    #[test]
    fn coming_back_on_its_own_cancels() {
        let mut w = Watchdog::default();
        w.observe(0, true, false);
        w.observe(3_000, false, false);
        w.observe(9_000, true, false);
        // Missing again: the clock starts over.
        assert_eq!(w.observe(12_000, false, false), Action::Nothing);
        assert_eq!(w.observe(24_000, false, false), Action::Nothing);
        assert_eq!(
            w.observe(27_000, false, false),
            Action::Restart {
                missing_for_ms: 15_000
            }
        );
    }

    #[test]
    fn retries_spaced_then_gives_up_once() {
        let mut w = Watchdog::default();
        w.observe(0, true, false);
        let mut restarts = 0;
        let mut gave_up = 0;
        let mut t = 3_000;
        while t < 20 * 60_000 {
            match w.observe(t, false, false) {
                Action::Restart { .. } => restarts += 1,
                Action::GiveUp => gave_up += 1,
                Action::Nothing => {}
            }
            t += 3_000;
        }
        assert_eq!(restarts, MAX_ATTEMPTS);
        assert_eq!(gave_up, 1);
    }

    #[test]
    fn a_working_taskbar_resets_the_give_up() {
        let mut w = Watchdog::default();
        w.observe(0, true, false);
        let mut t = 3_000;
        while t < 10 * 60_000 {
            w.observe(t, false, false);
            t += 3_000;
        }
        assert!(w.gave_up);
        w.observe(t, true, false);
        assert!(!w.gave_up);
    }
}
