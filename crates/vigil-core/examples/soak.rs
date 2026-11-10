//! Soak test of Vigil's per-tick pipeline: what the sampler thread does every
//! second or two, run many times in a row to expose slow leaks and costs.
//!
//! ```text
//! cargo run --release -p vigil-core --example soak -- real 3000
//! cargo run --release -p vigil-core --example soak -- churn 20000
//! ```
//!
//! * `real`: the real sampler on this machine (sysinfo, platform calls),
//!   then the insight engine, the journal detector, the history recorder and
//!   the JSON the UI receives. Per-stage timings, allocations and RSS.
//! * `churn`: synthetic snapshots with a fake clock (1.5 s per tick) and
//!   processes that come and go (new PIDs, one-off installer names), to show
//!   whether any long-lived structure grows without bound over hours.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use vigil_core::background::{self, Account, ProcFacts};
use vigil_core::history::Recorder;
use vigil_core::journal::Detector;
use vigil_core::model::*;
use vigil_core::sampler::{group_by_app, Sampler};
use vigil_core::InsightEngine;

struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
/// Bytes currently allocated (allocations minus frees).
static LIVE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

// SAFETY: forwards to the system allocator, only counting.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(l.size() as u64, Ordering::Relaxed);
        LIVE.fetch_add(l.size() as i64, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size() as i64, Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(n as u64, Ordering::Relaxed);
        LIVE.fetch_add(n as i64 - l.size() as i64, Ordering::Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

#[derive(Default)]
struct Stage {
    times: Vec<f64>,
    allocs: u64,
    bytes: u64,
}

impl Stage {
    fn run<T>(&mut self, f: impl FnOnce() -> T) -> T {
        let (a, b) = (
            ALLOCS.load(Ordering::Relaxed),
            BYTES.load(Ordering::Relaxed),
        );
        let t = Instant::now();
        let out = f();
        self.times.push(t.elapsed().as_secs_f64() * 1000.0);
        self.allocs += ALLOCS.load(Ordering::Relaxed) - a;
        self.bytes += BYTES.load(Ordering::Relaxed) - b;
        out
    }

    fn line(&self, name: &str) -> String {
        let mut t = self.times.clone();
        t.sort_by(f64::total_cmp);
        let q = |p: f64| t[((t.len() - 1) as f64 * p) as usize];
        let n = t.len().max(1) as u64;
        format!(
            "{name:<10} p50 {:>7.3} ms  p95 {:>7.3} ms  max {:>7.3} ms  allocs/tick {:>6}  KB alloc/tick {:>7.1}",
            q(0.5),
            q(0.95),
            q(1.0),
            self.allocs / n,
            self.bytes as f64 / n as f64 / 1024.0
        )
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "real".into());
    let ticks: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(2000);
    match mode.as_str() {
        "churn" => churn(ticks),
        "sysinfo" => sysinfo_only(ticks),
        "sizes" => sizes(),
        "disk" => disk_scan(&std::env::args().nth(2).unwrap_or_else(|| "/usr".into())),
        _ => real(ticks),
    }
}

fn real(ticks: usize) {
    let pace: u64 = std::env::args()
        .nth(3)
        .and_then(|s| s.parse().ok())
        .unwrap_or(5);
    let dir = std::env::temp_dir().join(format!("vigil-soak-{}", std::process::id()));
    let mut sampler = Sampler::new().expect("supported platform");
    let mut engine = InsightEngine::new();
    let mut detector = Detector::new();
    let mut recorder = Recorder::new(dir.clone());
    let (mut s_sample, mut s_analyze, mut s_detect, mut s_record, mut s_json) = Default::default();
    let mut payload = 0usize;
    let rss0 = rss_kb();
    println!("real mode, {ticks} ticks, RSS at start {rss0} KB");
    for i in 0..ticks {
        let snap = Stage::run(&mut s_sample, || sampler.sample());
        let (insights, health) = Stage::run(&mut s_analyze, || engine.analyze(&snap));
        let report = Report {
            snapshot: snap,
            insights,
            health,
            background: engine.take_background(),
        };
        Stage::run(&mut s_detect, || detector.observe(&report));
        Stage::run(&mut s_record, || recorder.observe(&report.snapshot));
        payload = Stage::run(&mut s_json, || {
            serde_json::to_string(&report).unwrap().len()
        });
        if i % (ticks / 10).max(1) == 0 {
            println!(
                "tick {i:>6}  RSS {:>7} KB  apps {:>4}  processes {:>5}  payload {:>6} B  {}",
                rss_kb(),
                report.snapshot.apps.len(),
                report
                    .snapshot
                    .apps
                    .iter()
                    .map(|a| a.processes.len())
                    .sum::<usize>(),
                payload,
                engine.stats()
            );
        }
        // sysinfo needs a little time between refreshes for CPU figures;
        // `real N <ms>` paces the ticks (time-windowed state needs real time).
        std::thread::sleep(std::time::Duration::from_millis(pace));
    }
    println!("{}", s_sample.line("sample"));
    println!("{}", s_analyze.line("analyze"));
    println!("{}", s_detect.line("journal"));
    println!("{}", s_record.line("history"));
    println!("{}", s_json.line("json"));
    println!(
        "RSS end {} KB (start {rss0} KB), last payload {payload} B",
        rss_kb()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A tiny xorshift: deterministic, no dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn proc(
    pid: u32,
    parent: Option<u32>,
    name: &str,
    started: u64,
    cpu: f32,
    mem: u64,
) -> ProcessInfo {
    ProcessInfo {
        pid,
        parent_pid: parent,
        name: name.into(),
        exe: None,
        cpu,
        memory: mem,
        working_set: mem,
        virtual_memory: mem * 2,
        disk_read: 0,
        disk_write: 0,
        net: NetUsage::default(),
        run_time_secs: 60,
        started_at: started,
        command_line: format!("\"C:\\Program Files\\{name}\" --type=renderer --flag=value").into(),
        depth: 0,
        background: None,
    }
}

fn churn(ticks: usize) {
    const GB: u64 = 1 << 30;
    const MB: u64 = 1 << 20;
    let dir = std::env::temp_dir().join(format!("vigil-churn-{}", std::process::id()));
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut engine = InsightEngine::new();
    let mut detector = Detector::new();
    let mut recorder = Recorder::new(dir.clone());
    let mut stage = Stage::default();

    // Stable processes plus a pool that churns: node/msbuild workers and
    // one-off installers with unique names.
    let mut next_pid = 10_000u32;
    let mut live: Vec<ProcessInfo> = Vec::new();
    for (i, name) in [
        "explorer.exe",
        "chrome.exe",
        "Teams.exe",
        "code.exe",
        "svchost.exe",
    ]
    .iter()
    .enumerate()
    {
        for k in 0..20 {
            let pid = 100 + (i as u32) * 100 + k;
            live.push(proc(
                pid,
                if k == 0 {
                    None
                } else {
                    Some(100 + i as u32 * 100)
                },
                name,
                1,
                0.5,
                120 * MB,
            ));
        }
    }
    let t0 = 1_700_000_000_000u64;
    let rss0 = rss_kb();
    println!(
        "churn mode, {ticks} ticks of 1.5 s (= {:.1} h), RSS at start {rss0} KB",
        ticks as f64 * 1.5 / 3600.0
    );
    for i in 0..ticks {
        let now = t0 + i as u64 * 1500;
        // Churn: a few short-lived workers start and end each tick.
        live.retain(|p| p.pid < 10_000 || rng.below(4) != 0);
        for _ in 0..rng.below(6) {
            next_pid += 4;
            let name = match rng.below(5) {
                0 => format!("setup_{}.exe", rng.below(1_000_000)),
                1 => "node.exe".to_owned(),
                2 => "MSBuild.exe".to_owned(),
                3 => "conhost.exe".to_owned(),
                _ => format!("tool{}.exe", rng.below(50_000)),
            };
            let cpu = rng.below(30) as f32;
            live.push(proc(
                next_pid,
                Some(400),
                &name,
                now / 1000,
                cpu,
                (rng.below(400) + 20) * MB,
            ));
        }
        // A leak-like app and a busy disk now and then.
        for p in live
            .iter_mut()
            .filter(|p| p.name == "Teams.exe" && p.pid == 300)
        {
            p.memory = 500 * MB + i as u64 * 64 * 1024;
        }
        let mut processes = live.clone();
        for p in processes.iter_mut() {
            if rng.below(10) == 0 {
                p.disk_read = rng.below(80) * MB;
            }
        }
        let facts = processes
            .iter()
            .map(|p| {
                (
                    p.pid,
                    ProcFacts {
                        session: Some(if p.name == "svchost.exe" { 0 } else { 1 }),
                        account: Account::User,
                        window: p.name != "svchost.exe",
                    },
                )
            })
            .collect();
        background::classify(&mut processes, &facts);
        let apps = group_by_app(processes, 16 * GB);
        let snap = Snapshot {
            timestamp_ms: now,
            uptime_secs: i as u64,
            machine: MachineInfo {
                host_name: "soak".into(),
                os_name: "soak".into(),
                cpu_brand: "soak".into(),
                logical_cores: 8,
                physical_cores: Some(4),
            },
            cpu: CpuStats {
                usage: rng.below(100) as f32,
                per_core: vec![10.0; 8],
            },
            memory: MemoryStats {
                total: 16 * GB,
                used: 12 * GB,
                available: 4 * GB,
                swap_total: 0,
                swap_used: 0,
                used_by_apps: 10 * GB,
                commit: None,
            },
            network: NetworkStats::default(),
            apps,
        };
        Stage::run(&mut stage, || {
            let (insights, health) = engine.analyze(&snap);
            let report = Report {
                snapshot: snap,
                insights,
                health,
                background: engine.take_background(),
            };
            detector.observe(&report);
            recorder.observe(&report.snapshot);
        });
        if i % (ticks / 10).max(1) == 0 {
            println!(
                "tick {i:>6}  RSS {:>7} KB  live processes {:>4}  {}",
                rss_kb(),
                live.len(),
                engine.stats()
            );
        }
    }
    println!("{}", stage.line("pipeline"));
    println!(
        "RSS end {} KB (start {rss0} KB)  {}  detector {}",
        rss_kb(),
        engine.stats(),
        detector.tracked()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The sysinfo refresh alone, as the sampler does it: what Vigil's own code
/// adds on top is `real`'s "sample" minus this.
fn sysinfo_only(ticks: usize) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let kind = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_exe(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet);
    let mut sys = System::new().expect("supported platform");
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let mut st = Stage::default();
    for _ in 0..ticks {
        Stage::run(&mut st, || {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind)
        });
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    println!("{}", st.line("sysinfo"));
    let mut nets = sysinfo::Networks::new_with_refreshed_list().expect("networks");
    let mut sn = Stage::default();
    for _ in 0..ticks {
        Stage::run(&mut sn, || nets.refresh(true));
    }
    println!("{}", sn.line("networks"));
}
#[allow(dead_code)]
fn sizes() {
    println!(
        "ProcessInfo {} B, AppGroup {} B",
        std::mem::size_of::<ProcessInfo>(),
        std::mem::size_of::<AppGroup>()
    );
}

/// Memory held by a finished Storage scan (the tree stays in memory while the
/// Storage view browses it).
fn disk_scan(path: &str) {
    let before = rss_kb();
    let live0 = LIVE.load(Ordering::Relaxed);
    let t = Instant::now();
    let tree = vigil_core::disk::scan(std::path::Path::new(path), &Default::default());
    let root = tree.node(0).expect("root");
    println!(
        "scan of {path}: {} folders, {} files in {:.1} s; tree holds {} KB ({} B per folder); RSS held {} KB (before {before} KB, after {} KB)",
        root.dirs,
        root.files,
        t.elapsed().as_secs_f64(),
        (LIVE.load(Ordering::Relaxed) - live0) / 1024,
        (LIVE.load(Ordering::Relaxed) - live0) / root.dirs.max(1) as i64,
        rss_kb().saturating_sub(before),
        rss_kb()
    );
    drop(tree);
}
