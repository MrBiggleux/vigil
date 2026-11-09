//! Collects raw measurements from the operating system.

use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use sysinfo::{
    CpuRefreshKind, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System,
    UpdateKind,
};

use crate::catalog;
use crate::format;
use crate::model::{
    percent, AppGroup, Category, CpuStats, MachineInfo, MemoryStats, ProcessInfo, Snapshot,
};
use crate::platform;

pub struct Sampler {
    sys: System,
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
            host_name: System::host_name().unwrap_or_else(|_| "This computer".into()),
            os_name: System::long_os_version().unwrap_or_else(|_| "Unknown OS".into()),
            cpu_brand: sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_owned())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| "Processor".into()),
            logical_cores: sys.cpus().len().max(1),
            physical_cores: System::physical_core_count().ok(),
        };

        Ok(Self {
            sys,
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
                ProcessInfo {
                    pid: p.pid().as_u32(),
                    parent_pid: p.parent().map(|pp| pp.as_u32()),
                    name: p.name().to_string_lossy().into_owned(),
                    exe: p.exe().map(|e| e.to_string_lossy().into_owned()),
                    cpu: (p.cpu_usage() / cores).clamp(0.0, 100.0),
                    memory: p.memory(),
                    virtual_memory: p.virtual_memory(),
                    disk_read: (disk.read_bytes as f64 / elapsed) as u64,
                    disk_write: (disk.written_bytes as f64 / elapsed) as u64,
                    run_time_secs: p.run_time(),
                }
            })
            .collect();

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
            apps,
        }
    }
}

fn process_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_exe(UpdateKind::OnlyIfNotSet)
}

/// Folds processes into apps, keyed by executable name. Sorted by memory, biggest first.
pub fn group_by_app(processes: Vec<ProcessInfo>, total_memory: u64) -> Vec<AppGroup> {
    let mut groups: HashMap<String, Vec<ProcessInfo>> = HashMap::new();
    for p in processes {
        groups
            .entry(catalog::normalize(&p.name))
            .or_default()
            .push(p);
    }

    let mut apps: Vec<AppGroup> = groups
        .into_iter()
        .map(|(key, mut procs)| {
            procs.sort_by_key(|p| std::cmp::Reverse(p.memory));
            let known = catalog::lookup(&key);
            let display_name = known
                .map(|k| k.name.to_owned())
                .unwrap_or_else(|| catalog::fallback_name(&procs[0].name));
            let category = known
                .map(|k| k.category)
                .unwrap_or_else(|| guess_category(&procs));

            let cpu: f32 = procs.iter().map(|p| p.cpu).sum::<f32>().min(100.0);
            let memory: u64 = procs.iter().map(|p| p.memory).sum();
            let virtual_memory = procs.iter().map(|p| p.virtual_memory).sum();
            let disk_read = procs.iter().map(|p| p.disk_read).sum();
            let disk_write = procs.iter().map(|p| p.disk_write).sum();

            AppGroup {
                summary: summarize(memory, total_memory, cpu, procs.len()),
                key,
                display_name,
                description: known.map(|k| k.description.to_owned()),
                tip: known.and_then(|k| k.tip).map(str::to_owned),
                category,
                cpu,
                memory,
                virtual_memory,
                disk_read,
                disk_write,
                process_count: procs.len(),
                processes: procs,
            }
        })
        .collect();

    apps.sort_by_key(|a| std::cmp::Reverse(a.memory));
    apps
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
    let mut text = format!(
        "Holds {} of memory ({} of your RAM)",
        format::bytes(memory),
        format::share(mem_pct)
    );
    if cpu >= 1.0 {
        text.push_str(&format!(" and uses {:.0}% of the processor", cpu));
    } else {
        text.push_str(" and is barely using the processor");
    }
    if count > 1 {
        text.push_str(&format!(", spread over {}", format::processes(count)));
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
            disk_read: 0,
            disk_write: 0,
            run_time_secs: 10,
        }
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
