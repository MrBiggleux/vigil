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
        (ok != 0).then(|| {
            (
                counters.PrivateWorkingSetSize as u64,
                counters.PrivateUsage as u64,
            )
        })
    }
}

#[cfg(not(windows))]
pub fn private_memory(_pid: u32) -> Option<(u64, u64)> {
    None
}
