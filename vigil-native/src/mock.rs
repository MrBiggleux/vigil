//! `VIGIL_MOCK=1`: a simulated work laptop instead of the real measurements,
//! the same one as the web preview (src/lib/mock.ts), so both versions can be
//! compared screen by screen. The processes go through the engine's own
//! grouping and insight rules: only the measurements are invented.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use vigil_core::background::{Activity, Background, BackgroundWatch};
use vigil_core::sampler::group_by_app;
use vigil_core::{
    CommitStats, CpuStats, InsightEngine, MachineInfo, MemoryStats, NetUsage, NetworkStats,
    ProcessInfo, Report, Snapshot,
};

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;
const TOTAL: u64 = 16 * GB;

pub fn enabled() -> bool {
    std::env::var_os("VIGIL_MOCK").is_some_and(|v| v != "0")
}

struct Seed {
    exe: &'static str,
    processes: u32,
    memory: u64,
    cpu: f32,
    disk: u64,
    net: u64,
    bg: Option<Background>,
}

const fn seed(exe: &'static str, processes: u32, memory: u64, cpu: f32) -> Seed {
    Seed {
        exe,
        processes,
        memory,
        cpu,
        disk: 0,
        net: 0,
        bg: None,
    }
}

fn seeds() -> Vec<Seed> {
    let bg = |activity, via| Some(Background { activity, via });
    vec![
        Seed {
            net: 900_000,
            ..seed("chrome.exe", 34, 2600 * MB, 6.0)
        },
        seed("vmmem", 1, 3100 * MB, 4.0),
        Seed {
            net: 350_000,
            ..seed("ms-teams.exe", 9, 1700 * MB, 3.0)
        },
        seed("devenv.exe", 1, 1400 * MB, 2.0),
        Seed {
            disk: 4 * MB,
            bg: bg(Activity::Defender, None),
            ..seed("MsMpEng.exe", 1, 380 * MB, 6.0)
        },
        Seed {
            disk: 45 * MB,
            bg: bg(Activity::ConfigManager, None),
            ..seed("CcmExec.exe", 3, 190 * MB, 31.0)
        },
        Seed {
            disk: 6 * MB,
            bg: bg(Activity::WindowsUpdate, None),
            ..seed("TiWorker.exe", 1, 240 * MB, 5.0)
        },
        seed("node.exe", 4, 900 * MB, 5.0),
        seed("Code.exe", 11, 850 * MB, 2.0),
        seed("OUTLOOK.EXE", 1, 520 * MB, 1.0),
        seed("Memory Compression", 1, 610 * MB, 0.3),
        Seed {
            bg: bg(Activity::Service, None),
            ..seed("svchost.exe", 82, 760 * MB, 1.5)
        },
        seed("dwm.exe", 1, 140 * MB, 2.0),
        seed("explorer.exe", 1, 210 * MB, 0.4),
        Seed {
            net: 1_400_000,
            ..seed("OneDrive.exe", 1, 120 * MB, 0.2)
        },
        Seed {
            bg: bg(Activity::Indexing, None),
            ..seed("SearchIndexer.exe", 1, 60 * MB, 0.6)
        },
        Seed {
            net: 40_000,
            ..seed("Spotify.exe", 6, 330 * MB, 0.5)
        },
    ]
}

/// A cheap, deterministic wobble so the charts move like real data.
fn jitter(value: f64, amount: f64, salt: u64, tick: u64) -> f64 {
    let x = ((tick.wrapping_mul(2654435761) ^ salt.wrapping_mul(40503)) % 1000) as f64 / 1000.0;
    (value * (1.0 + (x - 0.5) * amount)).max(0.0)
}

thread_local! {
    static ENGINE: RefCell<(InsightEngine, BackgroundWatch, u64)> =
        RefCell::new((InsightEngine::new(), BackgroundWatch::new(), 0));
}

pub fn report() -> Arc<Report> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default();
    ENGINE.with(|e| {
        let (engine, watch, tick) = &mut *e.borrow_mut();
        *tick += 1;
        let t = *tick;
        let mut processes = Vec::new();
        for (s, seed) in seeds().iter().enumerate() {
            let base = 1000 + s as u32 * 400;
            let memory = jitter(seed.memory as f64, 0.04, s as u64, t) as u64;
            let cpu = jitter(seed.cpu as f64, 0.9, s as u64 + 7, t) as f32;
            let disk = jitter(seed.disk as f64, 1.0, s as u64 + 3, t) as u64;
            let net = jitter(seed.net as f64, 1.2, s as u64 + 5, t) as u64;
            for i in 0..seed.processes {
                let main = i == 0;
                let weight = if seed.processes == 1 {
                    1.0
                } else if main {
                    0.4
                } else {
                    0.6 / (seed.processes - 1) as f64
                };
                processes.push(ProcessInfo {
                    pid: base + i * 4,
                    parent_pid: (!main).then_some(base),
                    name: seed.exe.into(),
                    exe: Some(format!(r"C:\Program Files\{}", seed.exe).into()),
                    cpu: (cpu as f64 * weight) as f32,
                    memory: (memory as f64 * weight) as u64,
                    working_set: (memory as f64 * weight * 1.4) as u64,
                    virtual_memory: (memory as f64 * weight * 1.6) as u64,
                    disk_read: if main { disk * 8 / 10 } else { 0 },
                    disk_write: if main { disk * 2 / 10 } else { 0 },
                    run_time_secs: 3600 + i as u64 * 120,
                    started_at: 1_700_000_000 + i as u64,
                    net: if main {
                        NetUsage {
                            received: net * 85 / 100,
                            sent: net * 15 / 100,
                            connections: if seed.net > 0 { 6 } else { 1 },
                        }
                    } else {
                        NetUsage::default()
                    },
                    command_line: format!(
                        "\"C:\\Program Files\\{}\" --type=renderer --id={i}",
                        seed.exe
                    )
                    .into(),
                    depth: u32::from(!main),
                    background: seed.bg,
                });
            }
        }
        let apps = group_by_app(processes, TOTAL);
        let used_by_apps = apps.iter().map(|a| a.memory).sum();
        let used = jitter(TOTAL as f64 * 0.84, 0.02, 99, t) as u64;
        let cpu: f32 = (apps.iter().map(|a| a.cpu).sum::<f32>() + 4.0).min(100.0);
        let network = NetworkStats {
            received: apps.iter().map(|a| a.net.received).sum::<u64>() + 20_000,
            sent: apps.iter().map(|a| a.net.sent).sum::<u64>() + 5_000,
            per_app: true,
        };
        let snapshot = Snapshot {
            timestamp_ms: now,
            uptime_secs: 4 * 86400 + 3 * 3600 + 1200,
            machine: MachineInfo {
                host_name: "WORK-LAPTOP".into(),
                os_name: "Windows 11 Enterprise 24H2".into(),
                cpu_brand: "Intel(R) Core(TM) i7-1365U".into(),
                logical_cores: 12,
                physical_cores: Some(10),
            },
            cpu: CpuStats {
                usage: cpu,
                per_core: (0..12)
                    .map(|i| jitter(cpu as f64, 1.4, i, t).min(100.0) as f32)
                    .collect(),
            },
            memory: MemoryStats {
                total: TOTAL,
                used,
                available: TOTAL - used,
                swap_total: 8 * GB,
                swap_used: GB,
                used_by_apps,
                commit: Some(CommitStats {
                    total: jitter(18.6 * GB as f64, 0.02, 98, t) as u64,
                    limit: TOTAL + 8 * GB,
                    peak: 20 * GB,
                    system_cache: 1900 * MB,
                    kernel_paged: 600 * MB,
                    kernel_nonpaged: 400 * MB,
                    handle_count: 128_400,
                    thread_count: 4310,
                }),
            },
            network,
            apps,
        };
        let (insights, health) = engine.analyze(&snapshot);
        watch.observe(&snapshot);
        let background = watch.view().clone();
        Arc::new(Report {
            snapshot,
            insights,
            health,
            background,
        })
    })
}
