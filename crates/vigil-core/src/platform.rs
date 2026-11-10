//! OS-specific extras that `sysinfo` does not expose.

use crate::model::CommitStats;

#[cfg(windows)]
pub fn commit_stats() -> Option<CommitStats> {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};

    // SAFETY: PERFORMANCE_INFORMATION is plain old data; we pass its exact size.
    let mut info: PERFORMANCE_INFORMATION = unsafe { zeroed() };
    let size = size_of::<PERFORMANCE_INFORMATION>() as u32;
    let ok = unsafe { GetPerformanceInfo(&mut info, size) };
    if ok == 0 {
        return None;
    }

    // Most fields are expressed in pages.
    let page = info.PageSize as u64;
    Some(CommitStats {
        total: info.CommitTotal as u64 * page,
        limit: info.CommitLimit as u64 * page,
        peak: info.CommitPeak as u64 * page,
        system_cache: info.SystemCache as u64 * page,
        kernel_paged: info.KernelPaged as u64 * page,
        kernel_nonpaged: info.KernelNonpaged as u64 * page,
        handle_count: info.HandleCount,
        thread_count: info.ThreadCount,
    })
}

#[cfg(not(windows))]
pub fn commit_stats() -> Option<CommitStats> {
    None
}

/// (private working set, private commit) of a process, as Task Manager
/// reports them. None when the process cannot be opened (protected ones).
#[cfg(windows)]
pub fn private_memory(pid: u32) -> Option<(u64, u64)> {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    // SAFETY: plain Win32 calls with a correctly sized, zeroed struct; the
    // handle is closed before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = zeroed();
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let ok = K32GetProcessMemoryInfo(
            handle,
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2 as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        );
        CloseHandle(handle);
        (ok != 0).then_some((
            counters.PrivateWorkingSetSize as u64,
            counters.PrivateUsage as u64,
        ))
    }
}

#[cfg(not(windows))]
pub fn private_memory(_pid: u32) -> Option<(u64, u64)> {
    None
}

/// Session, account and window facts per process, cached by (pid, start
/// time): the session and the account never change for a process. The set of
/// processes with a visible window is read once per call.
#[derive(Default)]
pub struct FactsCache {
    known: std::collections::HashMap<(u32, u64), (Option<u32>, crate::background::Account)>,
}

impl FactsCache {
    pub fn facts(
        &mut self,
        pids: &[(u32, u64)],
    ) -> std::collections::HashMap<u32, crate::background::ProcFacts> {
        let windows = visible_window_pids();
        let alive: std::collections::HashSet<(u32, u64)> = pids.iter().copied().collect();
        self.known.retain(|k, _| alive.contains(k));
        pids.iter()
            .map(|&(pid, started)| {
                let (session, account) = *self
                    .known
                    .entry((pid, started))
                    .or_insert_with(|| (session_of(pid), account_of(pid)));
                (
                    pid,
                    crate::background::ProcFacts {
                        session,
                        account,
                        window: windows.contains(&pid),
                    },
                )
            })
            .collect()
    }
}

#[cfg(windows)]
fn session_of(pid: u32) -> Option<u32> {
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let mut session = 0u32;
    // SAFETY: plain call with a valid out pointer.
    let ok = unsafe { ProcessIdToSessionId(pid, &mut session) };
    (ok != 0).then_some(session)
}

#[cfg(not(windows))]
fn session_of(_pid: u32) -> Option<u32> {
    None
}

/// SYSTEM, LOCAL SERVICE, NETWORK SERVICE or a person. A process whose token
/// can't be opened without admin rights is reported `Unknown`.
#[cfg(windows)]
fn account_of(pid: u32) -> crate::background::Account {
    use crate::background::Account;
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, IsWellKnownSid, TokenUser, WinLocalServiceSid, WinLocalSystemSid,
        WinNetworkServiceSid, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: handles are checked and closed; the buffer is sized by the first call
    // and aligned for TOKEN_USER (u64 storage).
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Account::Unknown;
        }
        let mut token: HANDLE = std::ptr::null_mut();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        CloseHandle(process);
        if opened == 0 {
            return Account::Unknown;
        }
        let mut needed = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        let mut buf = vec![
            0u64;
            (needed as usize)
                .div_ceil(8)
                .max(size_of::<TOKEN_USER>() / 8 + 1)
        ];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast(),
            (buf.len() * 8) as u32,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return Account::Unknown;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let sid = user.User.Sid;
        if IsWellKnownSid(sid, WinLocalSystemSid) != 0 {
            Account::System
        } else if IsWellKnownSid(sid, WinLocalServiceSid) != 0 {
            Account::LocalService
        } else if IsWellKnownSid(sid, WinNetworkServiceSid) != 0 {
            Account::NetworkService
        } else {
            Account::User
        }
    }
}

#[cfg(not(windows))]
fn account_of(_pid: u32) -> crate::background::Account {
    crate::background::Account::Unknown
}

/// PIDs owning a visible top-level window.
#[cfg(windows)]
fn visible_window_pids() -> std::collections::HashSet<u32> {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
    };

    unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam is the &mut HashSet passed below, alive during EnumWindows.
        unsafe {
            if IsWindowVisible(hwnd) != 0 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                let set = &mut *(lparam as *mut std::collections::HashSet<u32>);
                set.insert(pid);
            }
        }
        1
    }

    let mut set = std::collections::HashSet::new();
    // SAFETY: the callback only touches `set`, which outlives the call.
    unsafe {
        EnumWindows(Some(collect), &mut set as *mut _ as LPARAM);
    }
    set
}

#[cfg(not(windows))]
fn visible_window_pids() -> std::collections::HashSet<u32> {
    std::collections::HashSet::new()
}
