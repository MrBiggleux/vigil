//! Data shapes shared with the UI. Everything is serialized in camelCase so the
//! TypeScript side (`src/lib/types.ts`) can mirror it one-to-one.

use serde::Serialize;

use crate::background::{Background, BackgroundView};

/// Static facts about the machine. Cheap to resend with every report.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineInfo {
    pub host_name: String,
    pub os_name: String,
    pub cpu_brand: String,
    pub logical_cores: usize,
    pub physical_cores: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpuStats {
    /// Whole-machine usage, 0–100.
    pub usage: f32,
    /// Usage of each logical core, 0–100.
    pub per_core: Vec<f32>,
}

/// Windows "commit charge": memory that applications have *reserved* and that
/// must be backed by RAM or the page file. This is what Task Manager shows as
/// "Committed" and what most people mean by "virtual memory".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitStats {
    pub total: u64,
    pub limit: u64,
    pub peak: u64,
    /// File cache held in RAM (RAMMap's "Mapped File" + "Standby" are close cousins).
    pub system_cache: u64,
    pub kernel_paged: u64,
    pub kernel_nonpaged: u64,
    pub handle_count: u32,
    pub thread_count: u32,
}

/// Network use of a process or an app: bytes per second and open connections.
/// Per-process throughput needs Windows' network tracing (see `NetworkStats::per_app`);
/// without it only `connections` is filled in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetUsage {
    pub received: u64,
    pub sent: u64,
    /// Open TCP connections and UDP endpoints.
    pub connections: u32,
}

impl NetUsage {
    pub fn total(&self) -> u64 {
        self.received + self.sent
    }
}

impl std::ops::AddAssign for NetUsage {
    fn add_assign(&mut self, o: Self) {
        self.received += o.received;
        self.sent += o.sent;
        self.connections += o.connections;
    }
}

/// Whole-PC network traffic, from the network adapters' counters (bytes/s).
#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStats {
    pub received: u64,
    pub sent: u64,
    /// True when per-app throughput is measured (`NetUsage::received` / `sent`);
    /// false when only connections per app are known.
    pub per_app: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryStats {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    /// Sum of the physical memory (working sets) of every process.
    pub used_by_apps: u64,
    /// Only available on Windows.
    pub commit: Option<CommitStats>,
}

impl MemoryStats {
    pub fn used_percent(&self) -> f64 {
        percent(self.used, self.total)
    }

    pub fn commit_percent(&self) -> Option<f64> {
        self.commit.as_ref().map(|c| percent(c.total, c.limit))
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    /// Not in the live report (it is sent every second or two): the UI asks
    /// for it with `process_details` when an app is opened.
    #[serde(skip_serializing)]
    pub exe: Option<std::sync::Arc<str>>,
    /// Share of the *whole* processor, 0–100 (same convention as Task Manager).
    pub cpu: f32,
    /// Physical memory used by this process alone, bytes. On Windows this is
    /// the *private working set*, the figure Task Manager shows.
    pub memory: u64,
    /// Total working set, including memory shared with other processes.
    /// Not sent to the UI (it doesn't show it): the live report is sent every
    /// second or two, with hundreds of processes.
    #[serde(skip_serializing)]
    pub working_set: u64,
    /// Virtual / private committed memory, bytes.
    pub virtual_memory: u64,
    /// Bytes per second.
    pub disk_read: u64,
    /// Bytes per second.
    pub disk_write: u64,
    pub run_time_secs: u64,
    /// Unix time the process started (used to detect recycled parent PIDs).
    /// Not sent to the UI, like `working_set`.
    #[serde(skip_serializing)]
    pub started_at: u64,
    pub net: NetUsage,
    /// Full command line. Shown locally only; never sent to the AI assistant.
    /// Like `exe`, left out of the live report: often kilobytes per process.
    #[serde(skip_serializing)]
    pub command_line: std::sync::Arc<str>,
    /// Depth in the app's process tree (0 = the app's main process).
    pub depth: u32,
    /// Background work (service, IT agent, Windows maintenance), with the
    /// agent that launched it. None for the person's own programs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Browser,
    Communication,
    Office,
    Development,
    Media,
    Security,
    System,
    Background,
    Other,
}

/// Processes sharing the same executable, presented as a single "app" — the
/// same idea as Task Manager grouping 40 `chrome.exe` into "Google Chrome".
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppGroup {
    pub key: String,
    pub display_name: String,
    pub description: Option<String>,
    pub tip: Option<String>,
    pub category: Category,
    pub cpu: f32,
    pub memory: u64,
    pub virtual_memory: u64,
    pub disk_read: u64,
    pub disk_write: u64,
    pub net: NetUsage,
    /// See `ProcessInfo::background`: the busy managed activity, or
    /// "background service" when the whole app runs in the background.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
    pub process_count: usize,
    /// One plain-English sentence describing the app's footprint.
    pub summary: String,
    pub processes: Vec<ProcessInfo>,
}

/// Raw measurements for one instant, before interpretation.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub timestamp_ms: u64,
    pub uptime_secs: u64,
    pub machine: MachineInfo,
    pub cpu: CpuStats,
    pub memory: MemoryStats,
    pub network: NetworkStats,
    pub apps: Vec<AppGroup>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

/// One observation, written for a human.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Insight {
    /// Stable identifier, so the UI can animate an insight in and out.
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub detail: String,
    pub suggestion: Option<String>,
    pub app_key: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HealthStatus {
    Good,
    Busy,
    Strained,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub status: HealthStatus,
    pub headline: String,
    pub subline: String,
}

/// What the UI receives on every tick.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    #[serde(flatten)]
    pub snapshot: Snapshot,
    pub insights: Vec<Insight>,
    pub health: Health,
    /// Background work right now, and the episodes that just ended.
    pub background: BackgroundView,
}

pub(crate) fn percent(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 * 100.0 / whole as f64
    }
}
