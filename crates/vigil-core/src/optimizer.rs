//! The memory optimizer: lightens idle apps, and says honestly what it got.
//!
//! What it does: asks Windows to take back the memory of apps that have been
//! idle for a while (their *working set*: `EmptyWorkingSet`). Their pages go
//! to the standby list or the page file, and come back on their own when the
//! app needs them. That frees RAM for the app in front of you, at the cost of
//! a small delay when an idle app wakes up.
//!
//! What it doesn't do: it lowers neither the memory apps have *reserved*
//! (commit, "virtual memory") nor what an active app really uses. When that
//! is the problem, only closing or restarting apps helps: the optimizer lists
//! those levers (`levers`) and never pulls them on its own.
//!
//! Decision rules are pure and tested; the Windows calls are thin.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::control;
use crate::model::{AppGroup, Snapshot};

/// An app below this processor share counts as idle.
pub const IDLE_CPU: f32 = 1.0;
/// Idle at least this long before being lightened.
pub const IDLE_FOR_MS: u64 = 3 * 60_000;
/// Apps using less than this aren't worth it.
pub const FLOOR_BYTES: u64 = 50 * 1024 * 1024;
/// An app lightened less than this long ago is left alone.
pub const RETRIM_AFTER_MS: u64 = 15 * 60_000;
/// Forget apps not seen for this long (ended).
const FORGET_AFTER_MS: u64 = 2 * 60_000;
/// Big idle apps worth closing (lever).
pub const BIG_IDLE_BYTES: u64 = 700 * 1024 * 1024;
/// How long a lever's app must have been idle to be suggested for closing.
pub const BIG_IDLE_FOR_MS: u64 = 15 * 60_000;
/// Never trimmed: virtual machines (their memory is the guest's), and Windows' own.
const NEVER: &[&str] = &[
    "vmmem",
    "vmmemwsl",
    "memory compression",
    "system",
    "registry",
];

// ---------------------------------------------------------------- idle tracking

#[derive(Debug, Clone, Copy)]
struct Idle {
    /// Last time the app was busy (or first seen: idleness must be observed).
    busy_at: u64,
    seen_at: u64,
}

/// Per app, since when it has been idle. Bounded: ended apps are forgotten.
#[derive(Debug, Default)]
pub struct IdleTracker {
    apps: HashMap<String, Idle>,
}

impl IdleTracker {
    pub fn observe(&mut self, snap: &Snapshot) {
        let now = snap.timestamp_ms;
        for app in &snap.apps {
            let e = self.apps.entry(app.key.clone()).or_insert(Idle {
                busy_at: now,
                seen_at: now,
            });
            e.seen_at = now;
            if app.cpu >= IDLE_CPU {
                e.busy_at = now;
            }
        }
        self.apps
            .retain(|_, e| now.saturating_sub(e.seen_at) <= FORGET_AFTER_MS);
    }

    /// How long `key` has been idle, as far as Vigil has seen.
    pub fn idle_for(&self, key: &str, now: u64) -> u64 {
        self.apps
            .get(key)
            .map(|e| now.saturating_sub(e.busy_at))
            .unwrap_or(0)
    }

    pub fn len(&self) -> usize {
        self.apps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }
}

// ---------------------------------------------------------------- candidates

/// An idle app to lighten: the processes Vigil may touch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub key: String,
    pub name: String,
    pub pids: Vec<u32>,
    pub memory: u64,
}

fn untouchable(app: &AppGroup) -> bool {
    NEVER.contains(&app.key.as_str())
}

/// The apps to lighten now, biggest first.
///
/// `foreground` is the process of the window in front: its whole app is left
/// alone. `own` are Vigil's processes (itself and its window), left out too.
pub fn candidates(
    snap: &Snapshot,
    idle: &IdleTracker,
    trimmed: &HashMap<String, u64>,
    foreground: Option<u32>,
    own: &HashSet<u32>,
) -> Vec<Candidate> {
    let now = snap.timestamp_ms;
    let mut list: Vec<Candidate> = snap
        .apps
        .iter()
        .filter(|a| !untouchable(a))
        .filter(|a| a.memory >= FLOOR_BYTES)
        .filter(|a| {
            !a.processes
                .iter()
                .any(|p| Some(p.pid) == foreground || own.contains(&p.pid))
        })
        .filter(|a| idle.idle_for(&a.key, now) >= IDLE_FOR_MS)
        .filter(|a| {
            trimmed
                .get(&a.key)
                .is_none_or(|t| now.saturating_sub(*t) >= RETRIM_AFTER_MS)
        })
        .filter_map(|a| {
            let pids: Vec<u32> = a
                .processes
                .iter()
                .filter(|p| !control::is_protected(&p.name, p.pid))
                .map(|p| p.pid)
                .collect();
            (!pids.is_empty()).then(|| Candidate {
                key: a.key.clone(),
                name: a.display_name.clone(),
                pids,
                memory: a.memory,
            })
        })
        .collect();
    list.sort_by_key(|c| std::cmp::Reverse(c.memory));
    list
}

// ---------------------------------------------------------------- levers

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LeverKind {
    /// Memory climbing without coming down: restart the app.
    Leak,
    /// WSL / Docker virtual machine: `wsl --shutdown` gives it all back.
    VirtualMachine,
    /// A big app idle for a long time: closing it frees what it holds.
    IdleApp,
}

/// Something that really frees memory, for the user to decide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lever {
    pub kind: LeverKind,
    pub key: String,
    pub name: String,
    pub memory: u64,
    /// The app's main processes (ending them with their tree closes the app).
    pub pids: Vec<u32>,
    /// Idle for this long (idle apps).
    pub idle_ms: u64,
}

/// Real levers, biggest first. `leaking` are the keys of apps with a leak.
pub fn levers(
    snap: &Snapshot,
    idle: &IdleTracker,
    leaking: &HashSet<String>,
    foreground: Option<u32>,
    own: &HashSet<u32>,
) -> Vec<Lever> {
    let now = snap.timestamp_ms;
    let mut list: Vec<Lever> = snap
        .apps
        .iter()
        .filter(|a| !a.processes.iter().any(|p| own.contains(&p.pid)))
        .filter_map(|a| {
            let kind = if a.key == "vmmem" || a.key == "vmmemwsl" {
                (a.memory >= 500 * 1024 * 1024).then_some(LeverKind::VirtualMachine)
            } else if leaking.contains(&a.key) {
                Some(LeverKind::Leak)
            } else {
                let in_front = a.processes.iter().any(|p| Some(p.pid) == foreground);
                (!in_front
                    && a.memory >= BIG_IDLE_BYTES
                    && idle.idle_for(&a.key, now) >= BIG_IDLE_FOR_MS
                    && a.background.is_none()
                    && !a
                        .processes
                        .iter()
                        .any(|p| control::is_protected(&p.name, p.pid)))
                .then_some(LeverKind::IdleApp)
            }?;
            Some(Lever {
                kind,
                key: a.key.clone(),
                name: a.display_name.clone(),
                memory: a.memory,
                pids: a
                    .processes
                    .iter()
                    .filter(|p| p.depth == 0)
                    .map(|p| p.pid)
                    .collect(),
                idle_ms: idle.idle_for(&a.key, now),
            })
        })
        .collect();
    list.sort_by_key(|l| std::cmp::Reverse(l.memory));
    list.truncate(6);
    list
}

// ---------------------------------------------------------------- live mode

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveSettings {
    pub enabled: bool,
    /// RAM used, %, that starts an automatic run (70–95).
    pub threshold: u8,
}

impl Default for LiveSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold: 85,
        }
    }
}

impl LiveSettings {
    pub fn clamped(self) -> Self {
        Self {
            threshold: self.threshold.clamp(70, 95),
            ..self
        }
    }
}

/// Above the threshold this long before acting.
pub const SUSTAIN_MS: u64 = 60_000;
/// Re-armed below threshold − this.
pub const HYSTERESIS: f64 = 5.0;
/// At most one automatic run per this.
pub const COOLDOWN_MS: u64 = 12 * 60_000;
/// Still above after a run: try again at most this often.
pub const REARM_AFTER_MS: u64 = 60 * 60_000;

/// When the Live mode should run. Called every tick: cheap.
#[derive(Debug)]
pub struct LiveTrigger {
    above_since: Option<u64>,
    armed: bool,
    last_run: Option<u64>,
}

impl Default for LiveTrigger {
    fn default() -> Self {
        Self {
            above_since: None,
            armed: true,
            last_run: None,
        }
    }
}

impl LiveTrigger {
    pub fn observe(&mut self, now: u64, used_pct: f64, settings: LiveSettings) -> bool {
        if !settings.enabled {
            *self = Self {
                last_run: self.last_run,
                ..Self::default()
            };
            return false;
        }
        let threshold = f64::from(settings.clamped().threshold);
        if used_pct < threshold - HYSTERESIS {
            self.armed = true;
        }
        if self
            .last_run
            .is_some_and(|t| now.saturating_sub(t) >= REARM_AFTER_MS)
        {
            self.armed = true;
        }
        if used_pct < threshold {
            self.above_since = None;
            return false;
        }
        let since = *self.above_since.get_or_insert(now);
        let cooled = self
            .last_run
            .is_none_or(|t| now.saturating_sub(t) >= COOLDOWN_MS);
        if self.armed && cooled && now.saturating_sub(since) >= SUSTAIN_MS {
            self.armed = false;
            self.last_run = Some(now);
            return true;
        }
        false
    }

    /// A manual run counts for the cooldown too.
    pub fn ran(&mut self, now: u64) {
        self.last_run = Some(now);
    }
}

// ---------------------------------------------------------------- runs

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Trigger {
    Manual,
    Live,
    /// Vigil lightening itself while hidden.
    Own,
}

/// Physical memory at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemPoint {
    pub used: u64,
    pub available: u64,
    pub total: u64,
}

impl MemPoint {
    pub fn used_pct(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.used as f64 * 100.0 / self.total as f64
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub at_ms: u64,
    pub trigger: Trigger,
    pub before: MemPoint,
    /// About 2 s after.
    pub after: Option<MemPoint>,
    /// A few minutes after: what came back.
    pub later: Option<MemPoint>,
    /// Apps lightened (at least one process).
    pub apps: u32,
    /// Their names, biggest first (a few).
    pub names: Vec<String>,
    /// Sum of the working sets given back, as each process measured it.
    pub trimmed: u64,
    /// Processes Windows didn't let Vigil touch.
    pub refused: u32,
    /// Standby list: None not asked, Some(true) purged, Some(false) needs admin or failed.
    pub standby: Option<bool>,
    /// Virtual memory (commit) used, %: high means trimming can't help much.
    pub commit_pct: Option<f64>,
}

impl Run {
    /// Physical memory freed, measured from the system's figures (≥ 0).
    pub fn freed(&self) -> u64 {
        self.after
            .map(|a| a.available.saturating_sub(self.before.available))
            .unwrap_or(0)
    }

    /// Of what was freed, how much the apps took back since.
    pub fn came_back(&self) -> Option<u64> {
        let (after, later) = (self.after?, self.later?);
        Some(
            after
                .available
                .saturating_sub(later.available)
                .min(self.freed()),
        )
    }
}

/// Under this, a run "barely helped".
pub const SMALL_GAIN: u64 = 150 * 1024 * 1024;

/// One plain sentence for Activity and notifications.
pub fn run_text(run: &Run) -> (String, String) {
    let freed = crate::format::bytes(run.freed());
    let apps = run.apps;
    let before = run.before.used_pct().round() as u32;
    let after = run
        .after
        .map(|a| a.used_pct().round() as u32)
        .unwrap_or(before);
    let title = match run.trigger {
        Trigger::Live => crate::tr!(
            format!("Memory optimized automatically: {freed} freed"),
            format!("Mémoire optimisée automatiquement : {freed} libérés")
        ),
        _ => crate::tr!(
            format!("Memory optimized: {freed} freed"),
            format!("Mémoire optimisée : {freed} libérés")
        ),
    };
    let apps_text = crate::tr!(
        if apps == 1 {
            "1 idle app".to_owned()
        } else {
            format!("{apps} idle apps")
        },
        if apps == 1 {
            "1 application inactive".to_owned()
        } else {
            format!("{apps} applications inactives")
        }
    );
    let mut body = if apps == 0 {
        crate::tr!(
            "No app had been idle long enough to be lightened: what fills the memory is in use.".to_owned(),
            "Aucune application n'était inactive depuis assez longtemps pour être allégée : ce qui remplit la mémoire sert en ce moment.".to_owned()
        )
    } else if run.freed() < SMALL_GAIN {
        crate::tr!(
            format!("Vigil lightened {apps_text}, but only {freed} came free: the memory is mostly held by apps in use, or reserved."),
            format!("Vigil a allégé {apps_text}, mais seuls {freed} se sont libérés : la mémoire est surtout prise par des applications actives, ou réservée.")
        )
    } else {
        crate::tr!(
            format!("Vigil lightened {apps_text}: memory in use went from {before} % to {after} %. They get their memory back as soon as they need it."),
            format!("Vigil a allégé {apps_text} : la mémoire utilisée est passée de {before}\u{202f}% à {after}\u{202f}%. Elles récupèrent leur mémoire dès qu'elles en ont besoin.")
        )
    };
    if run.refused > 0 {
        body.push(' ');
        body.push_str(&crate::tr!(
            if run.refused == 1 {
                "Windows refused access to 1 process (protected or run as administrator).".to_owned()
            } else {
                format!("Windows refused access to {} processes (protected or run as administrator).", run.refused)
            },
            if run.refused == 1 {
                "Windows a refusé l'accès à 1 processus (protégé ou lancé en administrateur).".to_owned()
            } else {
                format!("Windows a refusé l'accès à {} processus (protégés ou lancés en administrateur).", run.refused)
            }
        ));
    }
    if run.commit_pct.is_some_and(|c| c >= 85.0) {
        body.push_str("\n\n");
        body.push_str(crate::tr!(
            "What runs short is virtual memory (reserved by apps), which lightening doesn't reduce: closing or restarting the biggest apps is what helps.",
            "Ce qui manque surtout, c'est la mémoire virtuelle (réservée par les applications), qu'alléger ne réduit pas : fermer ou redémarrer les plus grosses applications est ce qui aide."
        ));
    }
    (title, body)
}

// ---------------------------------------------------------------- system calls

/// Physical memory right now.
pub fn memory_now() -> MemPoint {
    use sysinfo::{MemoryRefreshKind, RefreshKind, System};
    let Ok(sys) = System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
    ) else {
        return MemPoint::default();
    };
    MemPoint {
        used: sys.used_memory(),
        available: sys.available_memory(),
        total: sys.total_memory(),
    }
}

/// What trimming a list of processes did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Trim {
    pub done: u32,
    pub refused: u32,
    /// Working set before − after, summed.
    pub given_back: u64,
}

/// Asks Windows to take back the working set of each process.
#[cfg(windows)]
pub fn trim(pids: &[u32]) -> Trim {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        K32EmptyWorkingSet, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
    };

    let mut out = Trim::default();
    for &pid in pids {
        // SAFETY: the handle is checked and closed; the counters struct is zeroed and sized.
        unsafe {
            let h = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            );
            if h.is_null() {
                out.refused += 1;
                continue;
            }
            let ws = |h| {
                let mut c: PROCESS_MEMORY_COUNTERS = zeroed();
                c.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                (K32GetProcessMemoryInfo(h, &mut c, c.cb) != 0).then_some(c.WorkingSetSize as u64)
            };
            let before = ws(h);
            if K32EmptyWorkingSet(h) != 0 {
                out.done += 1;
                if let (Some(b), Some(a)) = (before, ws(h)) {
                    out.given_back += b.saturating_sub(a);
                }
            } else {
                out.refused += 1;
            }
            CloseHandle(h);
        }
    }
    out
}

#[cfg(not(windows))]
pub fn trim(_pids: &[u32]) -> Trim {
    Trim::default()
}

/// The process of the window in front.
#[cfg(windows)]
pub fn foreground_pid() -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    // SAFETY: plain calls; a null window gives pid 0.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        (pid != 0).then_some(pid)
    }
}

#[cfg(not(windows))]
pub fn foreground_pid() -> Option<u32> {
    None
}

/// Is Vigil running with administrator rights (needed to purge the standby list)?
pub fn is_elevated() -> bool {
    crate::shell::is_elevated()
}

#[cfg(windows)]
windows_link::link!("ntdll.dll" "system" fn NtSetSystemInformation(class: i32, info: *const core::ffi::c_void, len: u32) -> i32);

/// Empties the standby list (cached file data Windows keeps "just in case").
/// Needs administrator rights; false when refused.
#[cfg(windows)]
pub fn purge_standby() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LUID};
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    const SYSTEM_MEMORY_LIST_INFORMATION: i32 = 80;
    const MEMORY_PURGE_STANDBY_LIST: u32 = 4;
    if !is_elevated() {
        return false;
    }
    let name: Vec<u16> = "SeProfileSingleProcessPrivilege\0".encode_utf16().collect();
    // SAFETY: the token is checked and closed; the structs are fully set.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        ) == 0
        {
            return false;
        }
        let mut luid = LUID {
            LowPart: 0,
            HighPart: 0,
        };
        let ok = LookupPrivilegeValueW(std::ptr::null(), name.as_ptr(), &mut luid) != 0 && {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            AdjustTokenPrivileges(token, 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut()) != 0
        };
        CloseHandle(token);
        if !ok {
            return false;
        }
        let command = MEMORY_PURGE_STANDBY_LIST;
        NtSetSystemInformation(
            SYSTEM_MEMORY_LIST_INFORMATION,
            &command as *const u32 as *const _,
            size_of_u32(),
        ) >= 0
    }
}

#[cfg(windows)]
const fn size_of_u32() -> u32 {
    std::mem::size_of::<u32>() as u32
}

#[cfg(not(windows))]
pub fn purge_standby() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    const MB: u64 = 1024 * 1024;

    fn process(pid: u32, name: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: None,
            name: name.into(),
            exe: None,
            cpu: 0.0,
            memory: 0,
            working_set: 0,
            virtual_memory: 0,
            disk_read: 0,
            disk_write: 0,
            net: NetUsage::default(),
            run_time_secs: 0,
            started_at: 0,
            command_line: Default::default(),
            depth: 0,
            background: None,
        }
    }

    fn app(key: &str, memory: u64, cpu: f32, pids: &[u32]) -> AppGroup {
        AppGroup {
            key: key.into(),
            display_name: key.into(),
            description: None,
            tip: None,
            category: Category::Other,
            cpu,
            memory,
            virtual_memory: memory,
            disk_read: 0,
            disk_write: 0,
            net: NetUsage::default(),
            process_count: pids.len(),
            summary: String::new(),
            processes: pids
                .iter()
                .map(|p| process(*p, &format!("{key}.exe")))
                .collect(),
            background: None,
        }
    }

    fn snap(at: u64, apps: Vec<AppGroup>) -> Snapshot {
        Snapshot {
            timestamp_ms: at,
            uptime_secs: 0,
            machine: MachineInfo {
                host_name: String::new(),
                os_name: String::new(),
                cpu_brand: String::new(),
                logical_cores: 4,
                physical_cores: None,
            },
            cpu: CpuStats {
                usage: 0.0,
                per_core: vec![],
            },
            memory: MemoryStats {
                total: 16 * 1024 * MB,
                used: 0,
                available: 0,
                swap_total: 0,
                swap_used: 0,
                used_by_apps: 0,
                commit: None,
            },
            network: NetworkStats::default(),
            apps,
        }
    }

    fn idle_for(minutes: u64, apps: Vec<AppGroup>) -> (IdleTracker, Snapshot) {
        let mut t = IdleTracker::default();
        let mut last = snap(0, apps.clone());
        for m in 0..=minutes {
            last = snap(m * 60_000, apps.clone());
            t.observe(&last);
        }
        (t, last)
    }

    #[test]
    fn only_idle_big_apps_are_candidates() {
        let apps = vec![
            app("teams", 900 * MB, 0.2, &[10, 11]),
            app("busy", 900 * MB, 12.0, &[20]),
            app("tiny", 10 * MB, 0.0, &[30]),
            app("vmmem", 4000 * MB, 0.1, &[40]),
        ];
        let (t, s) = idle_for(5, apps);
        let c = candidates(&s, &t, &HashMap::new(), None, &HashSet::new());
        assert_eq!(
            c.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
            ["teams"]
        );
        assert_eq!(c[0].pids, [10, 11]);
    }

    #[test]
    fn idleness_must_be_observed() {
        let (t, s) = idle_for(1, vec![app("teams", 900 * MB, 0.0, &[10])]);
        assert!(candidates(&s, &t, &HashMap::new(), None, &HashSet::new()).is_empty());
    }

    #[test]
    fn foreground_and_own_apps_are_left_alone() {
        let apps = vec![
            app("word", 400 * MB, 0.0, &[10, 11]),
            app("vigil", 300 * MB, 0.0, &[20, 21]),
        ];
        let (t, s) = idle_for(5, apps);
        let own: HashSet<u32> = [20].into();
        assert!(candidates(&s, &t, &HashMap::new(), Some(11), &own).is_empty());
    }

    #[test]
    fn recently_trimmed_apps_wait() {
        let (t, s) = idle_for(5, vec![app("teams", 900 * MB, 0.0, &[10])]);
        let trimmed: HashMap<String, u64> = [("teams".to_owned(), s.timestamp_ms - 60_000)].into();
        assert!(candidates(&s, &t, &trimmed, None, &HashSet::new()).is_empty());
        let trimmed: HashMap<String, u64> = [("teams".to_owned(), 0)].into();
        let mut later = s.clone();
        later.timestamp_ms = RETRIM_AFTER_MS + 1;
        let mut t = t;
        t.observe(&later);
        assert_eq!(
            candidates(&later, &t, &trimmed, None, &HashSet::new()).len(),
            1
        );
    }

    #[test]
    fn protected_processes_are_skipped() {
        let mut a = app("winlogon", 200 * MB, 0.0, &[10]);
        a.processes[0].name = "winlogon.exe".into();
        let (t, s) = idle_for(5, vec![a]);
        assert!(candidates(&s, &t, &HashMap::new(), None, &HashSet::new()).is_empty());
    }

    #[test]
    fn tracker_forgets_ended_apps() {
        let mut t = IdleTracker::default();
        for i in 0..10_000u64 {
            t.observe(&snap(
                i * 1000,
                vec![app(&format!("a{i}"), MB, 0.0, &[i as u32 + 10])],
            ));
        }
        assert!(t.len() <= 121, "{}", t.len());
    }

    #[test]
    fn levers_find_vms_leaks_and_big_idle_apps() {
        let apps = vec![
            app("vmmem", 3000 * MB, 0.1, &[101]),
            app("teams", 1200 * MB, 0.0, &[102]),
            app("chrome", 2000 * MB, 0.0, &[103]),
            app("small", 100 * MB, 0.0, &[104]),
        ];
        let (t, s) = idle_for(20, apps);
        let leaking: HashSet<String> = ["teams".to_owned()].into();
        let l = levers(&s, &t, &leaking, None, &HashSet::new());
        let kinds: Vec<_> = l.iter().map(|l| (l.key.as_str(), l.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("vmmem", LeverKind::VirtualMachine),
                ("chrome", LeverKind::IdleApp),
                ("teams", LeverKind::Leak)
            ]
        );
        // The app in front is never suggested for closing.
        let l = levers(&s, &t, &HashSet::new(), Some(103), &HashSet::new());
        assert!(!l.iter().any(|l| l.key == "chrome"));
    }

    fn live() -> LiveSettings {
        LiveSettings {
            enabled: true,
            threshold: 85,
        }
    }

    #[test]
    fn live_waits_for_a_sustained_high() {
        let mut tr = LiveTrigger::default();
        assert!(!tr.observe(0, 90.0, live()));
        assert!(!tr.observe(30_000, 90.0, live()));
        assert!(tr.observe(60_000, 90.0, live()));
        // A dip under the threshold restarts the clock.
        let mut tr = LiveTrigger::default();
        tr.observe(0, 90.0, live());
        tr.observe(30_000, 80.0, live());
        assert!(!tr.observe(70_000, 90.0, live()));
    }

    #[test]
    fn live_needs_to_rearm_and_cool_down() {
        let mut tr = LiveTrigger::default();
        tr.observe(0, 90.0, live());
        assert!(tr.observe(60_000, 90.0, live()));
        // Still high: not again until it went under 80 %…
        assert!(!tr.observe(30 * 60_000, 90.0, live()));
        tr.observe(31 * 60_000, 79.0, live());
        tr.observe(32 * 60_000, 90.0, live());
        assert!(tr.observe(33 * 60_000, 90.0, live()));
        // …and never twice within the cooldown.
        tr.observe(34 * 60_000, 70.0, live());
        tr.observe(35 * 60_000, 90.0, live());
        assert!(!tr.observe(37 * 60_000, 90.0, live()));
    }

    #[test]
    fn live_rearms_after_an_hour_high() {
        let mut tr = LiveTrigger::default();
        tr.observe(0, 90.0, live());
        assert!(tr.observe(60_000, 90.0, live()));
        let mut fired = 0;
        let mut t = 2 * 60_000;
        while t < 62 * 60_000 + 60_000 {
            if tr.observe(t, 90.0, live()) {
                fired += 1;
            }
            t += 3_000;
        }
        assert_eq!(fired, 1);
    }

    #[test]
    fn live_off_never_runs() {
        let mut tr = LiveTrigger::default();
        let off = LiveSettings::default();
        for t in (0..600_000).step_by(3_000) {
            assert!(!tr.observe(t, 99.0, off));
        }
    }

    #[test]
    fn run_figures() {
        let gb = 1024 * MB;
        let run = Run {
            at_ms: 0,
            trigger: Trigger::Manual,
            before: MemPoint {
                used: 14 * gb,
                available: 2 * gb,
                total: 16 * gb,
            },
            after: Some(MemPoint {
                used: 13 * gb,
                available: 3 * gb,
                total: 16 * gb,
            }),
            later: Some(MemPoint {
                used: 13 * gb + 300 * MB,
                available: 3 * gb - 300 * MB,
                total: 16 * gb,
            }),
            apps: 3,
            names: vec![],
            trimmed: gb,
            refused: 0,
            standby: None,
            commit_pct: Some(60.0),
        };
        assert_eq!(run.freed(), gb);
        assert_eq!(run.came_back(), Some(300 * MB));
        let (_, body) = run_text(&run);
        assert!(!body.is_empty());
    }
}
