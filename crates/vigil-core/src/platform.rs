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
