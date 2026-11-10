//! Collects raw measurements from the operating system.

use std::collections::HashMap;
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
            machine,
            last_refresh: Instant::now(),
        })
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
        let processes: Vec<ProcessInfo> = self
            .sys
            .processes()
            .values()
            // PID 0 is the "System Idle Process": its CPU is idle time, not work.
            .filter(|p| p.pid().as_u32() != 0)
            .map(|p| {
                let disk = p.disk_usage();
                let pid = p.pid().as_u32();
                // Task Manager's "Memory" column is the private working set;
                // sysinfo's figure includes shared pages. Prefer the former.
                let (memory, virtual_memory) =
                    platform::private_memory(pid).unwrap_or((p.memory(), p.virtual_memory()));
                ProcessInfo {
                    pid,
                    parent_pid: p.parent().map(|pp| pp.as_u32()),
                    name: p.name().to_string_lossy().into_owned(),
                    exe: p.exe().map(|e| e.to_string_lossy().into_owned()),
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
                    command_line: join_command_line(p.cmd()),
                    depth: 0,
                    background: None,
                }
            })
            .collect();

        let mut processes = processes;
        let pids: Vec<(u32, u64)> = processes.iter().map(|p| (p.pid, p.started_at)).collect();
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
fn app_root(pid: u32, by_pid: &HashMap<u32, &ProcessInfo>) -> u32 {
    let mut current = pid;
    for _ in 0..64 {
        let child = by_pid[&current];
        let Some(parent) = child.parent_pid.and_then(|pp| by_pid.get(&pp)) else {
            break;
        };
        // A parent that started after the child is a recycled PID, not a parent.
        if parent.pid == current || parent.started_at > child.started_at {
            break;
        }
        let parent_name = catalog::normalize(&parent.name);
        let child_name = catalog::normalize(&child.name);
        if LAUNCHERS.contains(&parent_name.as_str()) {
            break;
        }
        let stand_alone =
            catalog::lookup(&child_name).is_some() && !HELPERS.contains(&child_name.as_str());
        if parent_name != child_name && stand_alone {
            break;
        }
        current = parent.pid;
    }
    current
}

/// Folds processes into apps: each process joins the app that started it
/// (see `app_root`), so Teams includes its WebView2 helpers like in Task
/// Manager. Apps are keyed by their main executable. Sorted by memory.
pub fn group_by_app(processes: Vec<ProcessInfo>, total_memory: u64) -> Vec<AppGroup> {
    let keys: Vec<String> = {
        let by_pid: HashMap<u32, &ProcessInfo> = processes.iter().map(|p| (p.pid, p)).collect();
        processes
            .iter()
            .map(|p| catalog::normalize(&by_pid[&app_root(p.pid, &by_pid)].name))
            .collect()
    };
    let mut groups: HashMap<String, Vec<ProcessInfo>> = HashMap::new();
    for (p, key) in processes.into_iter().zip(keys) {
        groups.entry(key).or_default().push(p);
    }

    let mut apps: Vec<AppGroup> = groups
        .into_iter()
        .map(|(key, procs)| {
            let procs = as_tree(procs);
            let known = catalog::lookup(&key);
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
    let mut slots: Vec<Option<ProcessInfo>> = procs.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|(i, depth)| {
            slots[i].take().map(|mut p| {
                p.depth = depth;
                p
            })
        })
        .collect()
}

fn guess_category(procs: &[ProcessInfo]) -> Category {
    let in_windows_dir = procs.iter().any(|p| {
        p.exe
            .as_deref()
            .map(|e| e.to_lowercase().starts_with(r"c:\windows\"))
            .unwrap_or(false)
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
            command_line: String::new(),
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
