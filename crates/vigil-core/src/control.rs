//! Ending processes ("End task" / "End process tree").
//!
//! Refuses processes that would crash or lock Windows, and Vigil itself.
//! Children are ended before their parent so they cannot be respawned by it.

use std::collections::HashMap;

use serde::Serialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::catalog;

/// Ending any of these takes Windows down or logs the user out.
const PROTECTED: &[&str] = &[
    "system",
    "registry",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "lsaiso",
    "fontdrvhost",
    "memory compression",
    "secure system",
    "dwm",
    "init",
    "systemd",
    "launchd",
    "kernel_task",
];

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndReport {
    pub ended: Vec<String>,
    pub failed: Vec<String>,
    pub refused: Vec<String>,
}

pub fn is_protected(name: &str, pid: u32) -> bool {
    pid <= 4 || pid == std::process::id() || PROTECTED.contains(&catalog::normalize(name).as_str())
}

/// Ends `pids`, and with `tree`, everything they started (recursively).
pub fn end_processes(pids: &[u32], tree: bool) -> EndReport {
    let Ok(mut sys) = System::new() else {
        return EndReport {
            failed: pids.iter().map(|p| p.to_string()).collect(),
            ..Default::default()
        };
    };
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let procs = sys.processes();

    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in procs.values() {
        if let Some(parent) = p.parent() {
            // Ignore recycled parent PIDs: a parent cannot start after its child.
            let started_before = procs
                .get(&parent)
                .is_some_and(|pp| pp.start_time() <= p.start_time());
            if started_before && parent != p.pid() {
                children
                    .entry(parent.as_u32())
                    .or_default()
                    .push(p.pid().as_u32());
            }
        }
    }

    // Post-order: deepest descendants first, then the requested processes.
    let mut order = Vec::new();
    let mut seen = std::collections::HashSet::new();
    fn visit(
        pid: u32,
        tree: bool,
        children: &HashMap<u32, Vec<u32>>,
        seen: &mut std::collections::HashSet<u32>,
        order: &mut Vec<u32>,
    ) {
        if !seen.insert(pid) {
            return;
        }
        if tree {
            for &c in children.get(&pid).into_iter().flatten() {
                visit(c, tree, children, seen, order);
            }
        }
        order.push(pid);
    }
    for &pid in pids {
        visit(pid, tree, &children, &mut seen, &mut order);
    }

    let mut report = EndReport::default();
    for pid in order {
        let Some(p) = procs.get(&Pid::from_u32(pid)) else {
            continue;
        };
        let label = format!("{} ({pid})", p.name().to_string_lossy());
        if is_protected(&p.name().to_string_lossy(), pid) {
            report.refused.push(label);
        } else if p.kill() {
            report.ended.push(label);
        } else {
            report.failed.push(label);
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_critical_processes_and_itself() {
        assert!(is_protected("csrss.exe", 600));
        assert!(is_protected("anything", 4));
        assert!(is_protected("vigil", std::process::id()));
        assert!(!is_protected("ms-teams.exe", 4242));
    }

    #[test]
    fn ends_a_process_tree() {
        #[cfg(unix)]
        {
            use std::process::Command;
            // A shell that starts a child: both must end.
            let mut parent = Command::new("sh")
                .arg("-c")
                .arg("sleep 30 & wait")
                .spawn()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
            let report = end_processes(&[parent.id()], true);
            assert_eq!(report.ended.len(), 2, "{report:?}");
            assert!(parent.wait().is_ok());
        }
    }
}
