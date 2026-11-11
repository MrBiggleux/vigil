//! Collects raw measurements from the operating system.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use sysinfo::{
    CpuRefreshKind, MemoryRefreshKind, Networks, ProcessRefreshKind, ProcessesToUpdate,
    RefreshKind, System, UpdateKind,
};

use crate::catalog;
use crate::format;
use crate::model::{
    percent, AppGroup, Category, CpuStats, MachineInfo, MemoryStats, NetUsage, NetworkStats,
    ProcessInfo, Snapshot,
};
use crate::network::{self, NetMeter};
use crate::platform;

pub struct Sampler {
    sys: System,
    networks: Networks,
    net: NetMeter,
    facts: platform::FactsCache,
    /// Path and command line per (pid, start time): they never change for a
    /// process, and command lines are often kilobytes (browsers, Electron).
    /// Read once, shared afterwards; entries leave with their process.
    idents: HashMap<(u32, u64), Ident>,
    memory: platform::MemoryReader,
    machine: MachineInfo,
    last_refresh: Instant,
}

impl Sampler {
    pub fn new() -> Result<Self, sysinfo::Error> {
        let mut sys = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::everything())
                .with_memory(MemoryRefreshKind::everything()),
        )?;
        // Prime the process list: CPU usage is computed as a difference
        // between two refreshes, so the very first one is always zero.
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, process_refresh_kind());

        let machine = MachineInfo {
            host_name: System::host_name()
                .unwrap_or_else(|_| crate::tr!("This computer", "Cet ordinateur").into()),
            os_name: System::long_os_version()
                .unwrap_or_else(|_| crate::tr!("Unknown OS", "Système inconnu").into()),
            cpu_brand: sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_owned())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| crate::tr!("Processor", "Processeur").into()),
            logical_cores: sys.cpus().len().max(1),
            physical_cores: System::physical_core_count().ok(),
        };

        Ok(Self {
            sys,
            networks: Networks::new_with_refreshed_list()?,
            net: NetMeter::new(),
            facts: platform::FactsCache::default(),
            idents: HashMap::new(),
            memory: platform::MemoryReader::default(),
            machine,
            last_refresh: Instant::now(),
        })
    }

    /// Path, command line and memory handles leave with their process (or
    /// when its PID is reused: the key includes the start time).
    fn forget_gone(&mut self, pids: &[(u32, u64)]) {
        let alive: std::collections::HashSet<&(u32, u64)> = pids.iter().collect();
        self.idents.retain(|k, _| alive.contains(k));
        self.memory.forget(&alive);
    }

    /// Sizes of the per-process caches (for the `VIGIL_PERF` log): they follow
    /// the number of running processes and never grow beyond it.
    pub fn stats(&self) -> String {
        format!(
            "processes {} · idents {} · memory handles {} · facts {}",
            self.sys.processes().len(),
            self.idents.len(),
            self.memory.len(),
            self.facts.len(),
        )
    }

    /// Takes a new measurement. Call it at a steady pace (every 1–2 s is good):
    /// CPU and disk figures are averaged over the time since the previous call.
    pub fn sample(&mut self) -> Snapshot {
        let elapsed = self.last_refresh.elapsed().as_secs_f64().max(0.001);
        self.last_refresh = Instant::now();

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.networks.refresh(true);
        let mut network = adapters_traffic(&self.networks, elapsed);
        let mut net = self.net.sample();
        network.per_app = net.per_app;
        self.sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, process_refresh_kind());

        let cores = self.machine.logical_cores as f32;
        let idents = &mut self.idents;
        let reader = &mut self.memory;
        let processes: Vec<ProcessInfo> = self
            .sys
            .processes()
            .values()
            // PID 0 is the "System Idle Process": its CPU is idle time, not work.
            .filter(|p| p.pid().as_u32() != 0)
            // On Linux, sysinfo also lists every thread as a process carrying
            // its process's whole memory: counted, an app with 10 threads
            // would weigh 10 times its size. (Windows lists no threads.)
            .filter(|p| p.thread_kind().is_none())
            .map(|p| {
                let disk = p.disk_usage();
                let pid = p.pid().as_u32();
                // Task Manager's "Memory" column is the private working set;
                // sysinfo's figure includes shared pages. Prefer the former.
                let (memory, virtual_memory) = reader
                    .read(pid, p.start_time())
                    .unwrap_or((p.memory(), p.virtual_memory()));
                let ident = ident(idents, (pid, p.start_time()), p);
                ProcessInfo {
                    pid,
                    parent_pid: p.parent().map(|pp| pp.as_u32()),
                    name: p.name().to_string_lossy().into_owned(),
                    exe: ident.exe,
                    cpu: (p.cpu_usage() / cores).clamp(0.0, 100.0),
                    memory,
                    working_set: p.memory(),
                    virtual_memory,
                    disk_read: (disk.read_bytes as f64 / elapsed) as u64,
                    disk_write: (disk.written_bytes as f64 / elapsed) as u64,
                    net: {
                        let (rx, tx) = net.bytes.remove(&pid).unwrap_or_default();
                        NetUsage {
                            received: network::rate(rx, elapsed),
                            sent: network::rate(tx, elapsed),
                            connections: net.connections.get(&pid).copied().unwrap_or(0),
                        }
                    },
                    run_time_secs: p.run_time(),
                    started_at: p.start_time(),
                    command_line: ident.command_line,
                    depth: 0,
                    background: None,
                }
            })
            .collect();

        let mut processes = processes;
        let pids: Vec<(u32, u64)> = processes.iter().map(|p| (p.pid, p.started_at)).collect();
        self.forget_gone(&pids);
        let facts = self.facts.facts(&pids);
        crate::background::classify(&mut processes, &facts);

        let total_memory = self.sys.total_memory();
        let apps = group_by_app(processes, total_memory);
        let used_by_apps = apps.iter().map(|a| a.memory).sum();

        Snapshot {
            timestamp_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or_default(),
            uptime_secs: System::uptime().unwrap_or_default(),
            machine: self.machine.clone(),
            cpu: CpuStats {
                usage: self.sys.global_cpu_usage().clamp(0.0, 100.0),
                per_core: self.sys.cpus().iter().map(|c| c.usage()).collect(),
            },
            memory: MemoryStats {
                total: total_memory,
                used: self.sys.used_memory(),
                available: self.sys.available_memory(),
                swap_total: self.sys.total_swap(),
                swap_used: self.sys.used_swap(),
                used_by_apps,
                commit: platform::commit_stats(),
            },
            network,
            apps,
        }
    }
}

/// Whole-PC traffic in bytes/s since the previous refresh. Loopback and virtual
/// switches (WSL, Hyper-V) are left out: their traffic also crosses the real
/// adapter, so it would be counted twice.
fn adapters_traffic(networks: &Networks, elapsed: f64) -> NetworkStats {
    let (mut received, mut sent) = (0u64, 0u64);
    for (name, data) in networks.iter() {
        let n = name.to_string_lossy().to_lowercase();
        if n == "lo"
            || n.contains("loopback")
            || n.starts_with("vethernet")
            || n.starts_with("veth")
            || n.starts_with("docker")
        {
            continue;
        }
        received += data.received();
        sent += data.transmitted();
    }
    NetworkStats {
        received: (received as f64 / elapsed) as u64,
        sent: (sent as f64 / elapsed) as u64,
        per_app: false,
    }
}

fn process_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_exe(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet)
}

#[derive(Clone, Default)]
struct Ident {
    exe: Option<Arc<str>>,
    command_line: Arc<str>,
}

/// The cached path and command line of a process, read on first sight.
/// An empty command line (not readable yet, or access denied) is asked again
/// next time rather than cached.
fn ident(cache: &mut HashMap<(u32, u64), Ident>, key: (u32, u64), p: &sysinfo::Process) -> Ident {
    if let Some(known) = cache.get(&key) {
        return known.clone();
    }
    let ident = Ident {
        exe: p.exe().map(|e| Arc::from(e.to_string_lossy().as_ref())),
        command_line: Arc::from(join_command_line(p.cmd())),
    };
    if !ident.command_line.is_empty() {
        cache.insert(key, ident.clone());
    }
    ident
}

fn join_command_line(args: &[std::ffi::OsString]) -> String {
    args.iter()
        .map(|a| {
            let a = a.to_string_lossy();
            if a.contains(' ') && !a.starts_with('"') {
                format!("\"{a}\"")
            } else {
                a.into_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Processes whose children belong to the children themselves, not to them:
/// the Windows shell and service hosts, terminals and shells.
const LAUNCHERS: &[&str] = &[
    "system",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "svchost",
    "lsass",
    "explorer",
    "sihost",
    "userinit",
    "runtimebroker",
    "dllhost",
    "taskhostw",
    "startmenuexperiencehost",
    "searchhost",
    "shellexperiencehost",
    "applicationframehost",
    "cmd",
    "powershell",
    "pwsh",
    "windowsterminal",
    "openconsole",
    "wt",
    "wsl",
    "wslhost",
    "init",
    "systemd",
    "launchd",
    "bash",
    "zsh",
    "sh",
    "fish",
    "login",
    "sudo",
];

/// Helper processes that always count towards the app that started them.
const HELPERS: &[&str] = &["msedgewebview2", "conhost", "crashpad_handler", "werfault"];

/// Finds the process that represents the app `pid` belongs to, the way Task
/// Manager does: climb the parent chain until reaching a launcher (Explorer,
/// a service host, a terminal) or another stand-alone app.
///
/// Works on indices into `processes`, with every name normalized once per
/// tick (`norm`) rather than at each step of each chain.
fn app_root(
    start: usize,
    processes: &[ProcessInfo],
    norm: &[String],
    by_pid: &HashMap<u32, usize>,
) -> usize {
    let mut current = start;
    for _ in 0..64 {
        let child = &processes[current];
        let Some(&p) = child.parent_pid.and_then(|pp| by_pid.get(&pp)) else {
            break;
        };
        let parent = &processes[p];
        // A parent that started after the child is a recycled PID, not a parent.
        if p == current || parent.started_at > child.started_at {
            break;
        }
        let (parent_name, child_name) = (norm[p].as_str(), norm[current].as_str());
        if LAUNCHERS.contains(&parent_name) {
            break;
        }
        let stand_alone =
            catalog::lookup_key(child_name).is_some() && !HELPERS.contains(&child_name);
        if parent_name != child_name && stand_alone {
            break;
        }
        current = p;
    }
    current
}

/// Folds processes into apps: each process joins the app that started it
/// (see `app_root`), so Teams includes its WebView2 helpers like in Task
/// Manager. Apps are keyed by their main executable. Sorted by memory.
pub fn group_by_app(processes: Vec<ProcessInfo>, total_memory: u64) -> Vec<AppGroup> {
    let norm: Vec<String> = processes
        .iter()
        .map(|p| catalog::normalize(&p.name))
        .collect();
    let keys: Vec<String> = {
        let by_pid: HashMap<u32, usize> = processes
            .iter()
            .enumerate()
            .map(|(i, p)| (p.pid, i))
            .collect();
        (0..processes.len())
            .map(|i| norm[app_root(i, &processes, &norm, &by_pid)].clone())
            .collect()
    };
    drop(norm);
    // Each group's list gets its final size up front: no regrowth (and no
    // copies of the processes) while filling it.
    let mut sizes: HashMap<&str, usize> = HashMap::new();
    for key in &keys {
        *sizes.entry(key.as_str()).or_default() += 1;
    }
    let mut groups: HashMap<String, Vec<ProcessInfo>> = sizes
        .into_iter()
        .map(|(k, n)| (k.to_owned(), Vec::with_capacity(n)))
        .collect();
    for (p, key) in processes.into_iter().zip(&keys) {
        if let Some(group) = groups.get_mut(key) {
            group.push(p);
        }
    }

    let mut apps: Vec<AppGroup> = groups
        .into_iter()
        .map(|(key, procs)| {
            let procs = as_tree(procs);
            let known = catalog::lookup_key(&key);
            let display_name = known
                .map(|k| k.display_name().to_owned())
                .unwrap_or_else(|| {
                    let main = procs
                        .iter()
                        .find(|p| catalog::normalize(&p.name) == key)
                        .unwrap_or(&procs[0]);
                    catalog::fallback_name(&main.name)
                });
            let category = known
                .map(|k| k.category)
                .unwrap_or_else(|| guess_category(&procs));

            let cpu: f32 = procs.iter().map(|p| p.cpu).sum::<f32>().min(100.0);
            let memory: u64 = procs.iter().map(|p| p.memory).sum();
            let virtual_memory = procs.iter().map(|p| p.virtual_memory).sum();
            let disk_read = procs.iter().map(|p| p.disk_read).sum();
            let disk_write = procs.iter().map(|p| p.disk_write).sum();
            let mut net = NetUsage::default();
            for p in &procs {
                net += p.net;
            }

            AppGroup {
                summary: summarize(memory, total_memory, cpu, procs.len()),
                key,
                display_name,
                description: known.map(|k| k.description().to_owned()),
                tip: known.and_then(|k| k.tip()).map(str::to_owned),
                category,
                cpu,
                memory,
                virtual_memory,
                disk_read,
                disk_write,
                net,
                background: crate::background::app_background(&procs),
                process_count: procs.len(),
                processes: procs,
            }
        })
        .collect();

    apps.sort_by_key(|a| std::cmp::Reverse(a.memory));
    apps
}

/// Orders an app's processes as a tree (parents before children, biggest
/// branches first) and records each one's depth.
fn as_tree(mut procs: Vec<ProcessInfo>) -> Vec<ProcessInfo> {
    let pids: std::collections::HashSet<u32> = procs.iter().map(|p| p.pid).collect();
    procs.sort_by_key(|p| std::cmp::Reverse(p.memory));
    let mut children: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (i, p) in procs.iter().enumerate() {
        match p.parent_pid.filter(|pp| pids.contains(pp) && *pp != p.pid) {
            Some(pp) => children.entry(pp).or_default().push(i),
            None => roots.push(i),
        }
    }
    let mut order = Vec::with_capacity(procs.len());
    let mut stack: Vec<(usize, u32)> = roots.into_iter().rev().map(|i| (i, 0)).collect();
    let mut seen = vec![false; procs.len()];
    while let Some((i, depth)) = stack.pop() {
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        order.push((i, depth));
        if let Some(kids) = children.get(&procs[i].pid) {
            stack.extend(kids.iter().rev().map(|&k| (k, depth + 1)));
        }
    }
    // Anything left (parent cycles) goes at the end, flat.
    order.extend((0..procs.len()).filter(|&i| !seen[i]).map(|i| (i, 0)));
    for &(i, depth) in &order {
        procs[i].depth = depth;
    }
    // Reorder in place (position k takes the process at order[k]) by
    // following the permutation's cycles with swaps: no copy of the list.
    let mut placed = vec![false; procs.len()];
    for start in 0..procs.len() {
        let mut k = start;
        while !placed[k] {
            placed[k] = true;
            let from = order[k].0;
            if from == start {
                break;
            }
            procs.swap(k, from);
            k = from;
        }
    }
    procs
}

fn guess_category(procs: &[ProcessInfo]) -> Category {
    let in_windows_dir = procs.iter().any(|p| {
        // Compared without allocating a lowercase copy of the path.
        p.exe.as_deref().is_some_and(|e| {
            e.get(..11)
                .is_some_and(|head| head.eq_ignore_ascii_case(r"c:\windows\"))
        })
    });
    if in_windows_dir {
        Category::System
    } else {
        Category::Other
    }
}

fn summarize(memory: u64, total_memory: u64, cpu: f32, count: usize) -> String {
    let mem_pct = percent(memory, total_memory);
    let (size, share) = (format::bytes(memory), format::share(mem_pct));
    let mut text = crate::tr!(
        format!("Holds {size} of memory ({share} of your RAM)"),
        format!("Occupe {size} de mémoire ({share} de votre mémoire vive)")
    );
    if cpu >= 1.0 {
        let load = format::pct(cpu as f64);
        text.push_str(&crate::tr!(
            format!(" and uses {load} of the processor"),
            format!(" et utilise {load} du processeur")
        ));
    } else {
        text.push_str(crate::tr!(
            " and is barely using the processor",
            " et sollicite à peine le processeur"
        ));
    }
    if count > 1 {
        let n = format::processes(count);
        text.push_str(&crate::tr!(
            format!(", spread over {n}"),
            format!(", le tout réparti sur {n}")
        ));
    }
    text.push('.');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parents come before their children, biggest branches first, with
    /// their depth; the in-place reordering must not lose or duplicate any.
    #[test]
    fn processes_are_ordered_as_a_tree() {
        let mb = 1024 * 1024;
        let mut list = vec![
            proc(30, "child-small", 0.0, 5 * mb),
            proc(10, "root", 0.0, 50 * mb),
            proc(21, "grandchild", 0.0, 80 * mb),
            proc(20, "child-big", 0.0, 60 * mb),
            proc(40, "other-root", 0.0, 100 * mb),
            proc(31, "leaf", 0.0, mb),
        ];
        for (pid, parent) in [(30, 10), (21, 20), (20, 10), (31, 30)] {
            list.iter_mut().find(|p| p.pid == pid).unwrap().parent_pid = Some(parent);
        }
        let tree = as_tree(list);
        let order: Vec<(u32, u32)> = tree.iter().map(|p| (p.pid, p.depth)).collect();
        assert_eq!(
            order,
            vec![(40, 0), (10, 0), (20, 1), (21, 2), (30, 1), (31, 2)]
        );
    }

    /// A dev machine starts and ends processes all day (node, msbuild,
    /// installers): the per-process caches must hold only the live ones.
    #[test]
    fn per_process_caches_forget_ended_processes() {
        let mut sampler = Sampler::new().expect("supported platform");
        let mut facts = platform::FactsCache::default();
        for round in 0..100u32 {
            let pids: Vec<(u32, u64)> = (0..100)
                .map(|i| (round * 100 + i, u64::from(round)))
                .collect();
            for &key in &pids {
                sampler.idents.insert(key, Ident::default());
            }
            sampler.forget_gone(&pids);
            facts.facts(&pids);
        }
        // 10 000 processes came and went; the last 100 are alive.
        assert_eq!(sampler.idents.len(), 100);
        assert_eq!(facts.len(), 100);
        // A reused PID (same pid, new start time) is a new process.
        sampler.forget_gone(&[(9_950, 1_000)]);
        assert!(sampler.idents.is_empty());
    }

    fn proc(pid: u32, name: &str, cpu: f32, memory: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            parent_pid: None,
            name: name.into(),
            exe: None,
            cpu,
            memory,
            virtual_memory: memory * 2,
            working_set: memory,
            disk_read: 0,
            disk_write: 0,
            net: NetUsage::default(),
            run_time_secs: 10,
            started_at: 1000 + pid as u64,
            command_line: "".into(),
            depth: 0,
            background: None,
        }
    }

    fn child(pid: u32, parent: u32, name: &str, memory: u64) -> ProcessInfo {
        ProcessInfo {
            parent_pid: Some(parent),
            ..proc(pid, name, 1.0, memory)
        }
    }

    #[test]
    fn helpers_join_the_app_that_started_them() {
        let mb = 1024 * 1024;
        let apps = group_by_app(
            vec![
                proc(10, "explorer.exe", 0.0, 50 * mb),
                child(20, 10, "ms-teams.exe", 100 * mb),
                child(21, 20, "msedgewebview2.exe", 400 * mb),
                child(22, 21, "msedgewebview2.exe", 500 * mb),
                // Started from Teams, but a stand-alone app: stays Chrome.
                child(30, 20, "chrome.exe", 300 * mb),
                child(31, 30, "chrome.exe", 200 * mb),
                // Started from a terminal: its own app.
                child(40, 10, "WindowsTerminal.exe", 20 * mb),
                child(41, 40, "pwsh.exe", 30 * mb),
                child(42, 41, "node.exe", 250 * mb),
            ],
            16 * 1024 * mb,
        );
        let find = |key: &str| apps.iter().find(|a| a.key == key).unwrap();
        let teams = find("ms-teams");
        assert_eq!(teams.process_count, 3);
        assert_eq!(teams.memory, 1000 * mb);
        assert_eq!(teams.processes[0].pid, 20, "main process first");
        assert_eq!(
            teams.processes.iter().map(|p| p.depth).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        assert_eq!(find("chrome").process_count, 2);
        assert_eq!(find("node").process_count, 1);
        assert!(apps.iter().all(|a| a.key != "msedgewebview2"));
    }

    #[test]
    fn recycled_parent_pids_are_ignored() {
        let mb = 1024 * 1024;
        // PID 50 was reused by a process that started after its "child".
        let mut parent = proc(50, "ms-teams.exe", 0.0, 10 * mb);
        parent.started_at = 9999;
        let apps = group_by_app(
            vec![parent, child(60, 50, "unknown-tool.exe", mb)],
            16 * 1024 * mb,
        );
        assert_eq!(apps.len(), 2);
    }

    #[test]
    fn groups_processes_by_executable() {
        let gb = 1024 * 1024 * 1024;
        let apps = group_by_app(
            vec![
                proc(1, "chrome.exe", 5.0, gb),
                proc(2, "chrome.exe", 3.0, gb / 2),
                proc(3, "Code.exe", 1.0, gb / 4),
            ],
            16 * gb,
        );
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].display_name, "Google Chrome");
        assert_eq!(apps[0].process_count, 2);
        assert_eq!(apps[0].memory, gb + gb / 2);
        assert!((apps[0].cpu - 8.0).abs() < f32::EPSILON);
        assert!(
            apps[0].summary.contains("2 processes"),
            "{}",
            apps[0].summary
        );
        assert_eq!(apps[1].display_name, "Visual Studio Code");
    }

    #[test]
    fn samples_the_real_machine() {
        let mut sampler = Sampler::new().expect("sysinfo is supported here");
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        let snapshot = sampler.sample();
        assert!(snapshot.memory.total > 0);
        assert!(!snapshot.apps.is_empty());
        assert!(snapshot.cpu.usage >= 0.0 && snapshot.cpu.usage <= 100.0);
    }
}
