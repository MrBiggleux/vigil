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

/// Reads each process's (private working set, private commit), as Task
/// Manager reports them.
///
/// One handle per process, kept while the process lives (keyed by pid and
/// start time), instead of opening and closing ~300 handles at every tick;
/// processes that refuse to be opened (protected ones) are not asked again.
/// `forget` closes the handles of processes that ended.
#[derive(Default)]
pub struct MemoryReader {
    #[cfg(windows)]
    handles: std::collections::HashMap<(u32, u64), Option<win::Handle>>,
}

impl MemoryReader {
    /// None when the process can't be opened: the caller falls back to sysinfo.
    #[cfg(windows)]
    pub fn read(&mut self, pid: u32, started: u64) -> Option<(u64, u64)> {
        self.handles
            .entry((pid, started))
            .or_insert_with(|| win::Handle::open(pid))
            .as_ref()
            .and_then(win::Handle::private_memory)
    }

    #[cfg(not(windows))]
    pub fn read(&mut self, _pid: u32, _started: u64) -> Option<(u64, u64)> {
        None
    }

    /// Keeps only the processes still alive.
    pub fn forget(&mut self, _alive: &std::collections::HashSet<&(u32, u64)>) {
        #[cfg(windows)]
        self.handles.retain(|k, _| _alive.contains(k));
    }

    /// Handles held (for the `VIGIL_PERF` log).
    pub fn len(&self) -> usize {
        #[cfg(windows)]
        return self.handles.len();
        #[cfg(not(windows))]
        0
    }
}

#[cfg(windows)]
mod win {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    /// A process handle, closed on drop. Stored as an integer so the sampler
    /// stays `Send`.
    pub struct Handle(usize);

    impl Handle {
        pub fn open(pid: u32) -> Option<Self> {
            // SAFETY: plain call; a null handle means failure.
            let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            (!h.is_null()).then_some(Self(h as usize))
        }

        pub fn private_memory(&self) -> Option<(u64, u64)> {
            // SAFETY: a live handle (closed only on drop) and a correctly
            // sized, zeroed struct.
            unsafe {
                let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = zeroed();
                counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
                let ok = K32GetProcessMemoryInfo(
                    self.0 as _,
                    &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2
                        as *mut PROCESS_MEMORY_COUNTERS,
                    counters.cb,
                );
                (ok != 0).then_some((
                    counters.PrivateWorkingSetSize as u64,
                    counters.PrivateUsage as u64,
                ))
            }
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from OpenProcess and is closed once.
            unsafe { CloseHandle(self.0 as _) };
        }
    }
}

/// The current thread gives way to the rest of the PC.
pub fn lower_thread_priority() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        // SAFETY: the pseudo-handle of the current thread needs no closing.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }
}

/// A process, as listed by `process_list`.
pub struct ListedProcess {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
}

/// Every process with its parent and name, and nothing else: no process is
/// opened, so it costs a few milliseconds and can run every second.
#[cfg(windows)]
pub fn process_list() -> Vec<ListedProcess> {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut list = Vec::with_capacity(400);
    // SAFETY: the snapshot handle is checked and closed; the entry is plain
    // old data with its size filled in, as the API asks.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return list;
        }
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut e) != 0;
        while more {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            list.push(ListedProcess {
                pid: e.th32ProcessID,
                parent: e.th32ParentProcessID,
                name: String::from_utf16_lossy(&e.szExeFile[..len]),
            });
            more = Process32NextW(snapshot, &mut e) != 0;
        }
        CloseHandle(snapshot);
    }
    list
}

#[cfg(not(windows))]
pub fn process_list() -> Vec<ListedProcess> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let Ok(mut sys) = System::new() else {
        return Vec::new();
    };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().without_tasks(),
    );
    sys.processes()
        .iter()
        .map(|(pid, p)| ListedProcess {
            pid: pid.as_u32(),
            parent: p.parent().map(|p| p.as_u32()).unwrap_or(0),
            name: p.name().to_string_lossy().into_owned(),
        })
        .collect()
}

/// Session, account and window facts per process, cached by (pid, start
/// time): the session and the account never change for a process. The set of
/// processes with a visible window is read once per call.
#[derive(Default)]
pub struct FactsCache {
    known: std::collections::HashMap<(u32, u64), (Option<u32>, crate::background::Account)>,
}

impl FactsCache {
    /// Processes known (for the `VIGIL_PERF` log).
    pub fn len(&self) -> usize {
        self.known.len()
    }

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

/// Vigil's own process: private memory, working set (resident memory) and
/// open handles, for the `VIGIL_PERF` log. The WebView2 processes are
/// separate: see the app group that contains Vigil in the report.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnUsage {
    pub private_bytes: u64,
    pub resident: u64,
    pub handles: u32,
}

#[cfg(windows)]
pub fn own_usage() -> OwnUsage {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    // SAFETY: the pseudo-handle of the current process needs no closing; the
    // struct is zeroed and sized.
    unsafe {
        let me = GetCurrentProcess();
        let mut c: PROCESS_MEMORY_COUNTERS_EX2 = zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        K32GetProcessMemoryInfo(
            me,
            &mut c as *mut PROCESS_MEMORY_COUNTERS_EX2 as *mut PROCESS_MEMORY_COUNTERS,
            c.cb,
        );
        let mut handles = 0u32;
        GetProcessHandleCount(me, &mut handles);
        OwnUsage {
            private_bytes: c.PrivateUsage as u64,
            resident: c.WorkingSetSize as u64,
            handles,
        }
    }
}

#[cfg(not(windows))]
pub fn own_usage() -> OwnUsage {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = |key: &str| {
        status
            .lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
            .unwrap_or(0)
            * 1024
    };
    OwnUsage {
        private_bytes: kb("RssAnon:"),
        resident: kb("VmRSS:"),
        handles: std::fs::read_dir("/proc/self/fd")
            .map(|d| d.count() as u32)
            .unwrap_or(0),
    }
}
