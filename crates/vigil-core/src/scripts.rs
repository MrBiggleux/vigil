//! Scripts that run in the background: PowerShell, batch files, VBScript,
//! HTA and Python started without a window, by a scheduled task, an IT agent,
//! a service or a program.
//!
//! Two uses:
//! - [`background_script`]: is this process one of them, and who started it?
//!   The live report marks its processes with it (`background::classify`);
//! - [`Watcher`]: a very light look at the process list every second, because
//!   most scripts end before the normal measurement (every 1.5 to 3 s) sees
//!   them, and because few of them ever use enough processor to matter.
//!
//! What it can't see: scripts shorter than about a second, and the command
//! line of processes of other accounts unless Vigil runs as administrator
//! (the script is still reported, without its name).

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::background::{self, Activity, ProcFacts};
use crate::catalog;
use crate::tr;

/// A one-line command started by a program is only reported when it lasts:
/// many apps run `cmd /c …` for an instant, all day long.
const COMMAND_MIN: Duration = Duration::from_secs(10);

// ---------------------------------------------------------------- what runs

/// What an interpreter was asked to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// "PowerShell", "Batch"…
    pub interpreter: &'static str,
    /// The script's file name, without its folder. None for a command typed on
    /// the command line, or when the command line can't be read.
    pub file: Option<String>,
    /// Asked not to show a window (`-WindowStyle Hidden`), or a host that
    /// never shows one (wscript, pythonw).
    pub hidden: bool,
    /// The command line couldn't be read (another account's process).
    pub unreadable: bool,
}

/// The interpreter behind an executable's name (lowercase, without `.exe`).
fn interpreter(name: &str) -> Option<&'static str> {
    Some(match name {
        "powershell" | "pwsh" => "PowerShell",
        "cmd" => "Batch",
        "wscript" | "cscript" => "Windows Script Host",
        "mshta" => "HTA",
        "python" | "python3" | "pythonw" | "py" | "pyw" => "Python",
        _ => return None,
    })
}

fn extensions(interpreter: &str) -> &'static [&'static str] {
    match interpreter {
        "PowerShell" => &[".ps1"],
        "Batch" => &[".bat", ".cmd"],
        "Windows Script Host" => &[".vbs", ".vbe", ".js", ".jse", ".wsf"],
        "HTA" => &[".hta"],
        _ => &[".pyw", ".py"],
    }
}

/// The script's file name in a command line. The quotes may already be gone
/// and the path may contain spaces: look for the extension, then back to the
/// folder separator.
fn script_file(command_line: &str, extensions: &[&str]) -> Option<String> {
    // Same byte positions as the original: only ASCII letters change.
    let lower = command_line.to_ascii_lowercase();
    let (start, end) = extensions
        .iter()
        .flat_map(|ext| lower.match_indices(ext).map(|(i, m)| (i, i + m.len())))
        .filter(|&(i, end)| {
            let ends = lower[end..].chars().next();
            i > 0 && ends.is_none_or(|c| c.is_whitespace() || "\"';&|),".contains(c))
        })
        .min()?;
    let before = &command_line[..start];
    let mut name = before
        .rsplit(['\\', '/', '"', '\''])
        .next()
        .unwrap_or(before);
    // No folder before the name: the piece still holds the options.
    if name.contains(" -") || name.to_ascii_lowercase().contains(".exe ") || name.contains(" /") {
        name = name.rsplit(' ').next().unwrap_or(name);
    } else if let Some(rest) = name
        .split_once(' ')
        .filter(|(first, _)| first.len() <= 2 && before.ends_with(&format!("/{name}")))
        .map(|(_, rest)| rest)
    {
        // `cmd /c backup.bat`: the option's own slash was taken for a folder.
        name = rest;
    }
    let name = name.trim();
    (!name.is_empty()).then(|| format!("{name}{}", &command_line[start..end]))
}

/// Is `token` this PowerShell parameter, possibly shortened (`-enc`)?
fn is_parameter(token: &str, full: &str) -> bool {
    token
        .strip_prefix(['-', '/'])
        .is_some_and(|t| !t.is_empty() && full.starts_with(t))
}

/// What an interpreter runs; None for another program, or for an
/// interpreter opened to type commands in.
pub fn script_of(exe_name: &str, command_line: &str) -> Option<Script> {
    let name = catalog::normalize(exe_name);
    let interpreter = interpreter(&name)?;
    let windowless = matches!(name.as_str(), "wscript" | "pythonw" | "pyw");
    if command_line.trim().is_empty() {
        // Python alone says nothing: many apps are written in it.
        return (interpreter != "Python").then_some(Script {
            interpreter,
            file: None,
            hidden: windowless,
            unreadable: true,
        });
    }
    let file = script_file(command_line, extensions(interpreter));
    let lower = command_line.to_lowercase();
    let tokens: Vec<&str> = lower
        .split_whitespace()
        .map(|t| t.trim_matches(['"', '\'']))
        .collect();
    let hidden = windowless
        || interpreter == "PowerShell"
            && tokens
                .windows(2)
                .any(|w| is_parameter(w[0], "windowstyle") && matches!(w[1], "hidden" | "1"));
    let runs = match interpreter {
        "PowerShell" => {
            // `-NoExit` keeps the prompt open: an editor's terminal.
            !tokens.contains(&"-noexit")
                && (file.is_some()
                    || hidden
                    || tokens.iter().skip(1).any(|t| {
                        is_parameter(t, "command")
                            || is_parameter(t, "file")
                            || is_parameter(t, "encodedcommand")
                            || matches!(*t, "-ec")
                    }))
        }
        "Batch" => {
            !tokens.iter().any(|t| t.starts_with("/k"))
                && tokens
                    .iter()
                    .any(|t| t.starts_with("/c") || t.starts_with("/r"))
        }
        "Python" => file.is_some(),
        _ => true,
    };
    runs.then_some(Script {
        interpreter,
        file,
        hidden,
        unreadable: false,
    })
}

// ---------------------------------------------------------------- who started it

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launcher {
    /// Intune, Configuration Manager, Group Policy…
    Agent(Activity),
    ScheduledTask,
    /// Another program, by its executable name.
    Program(String),
    /// The person's desktop (a shortcut, the Startup folder), hidden on purpose.
    Desktop,
    /// It has already ended.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundScript {
    pub script: Script,
    pub launcher: Launcher,
    /// Started directly by another background script: part of the same work.
    pub nested: bool,
    /// Certain without looking at the windows: outside the person's session,
    /// an agent's work, or hidden on purpose.
    pub sure: bool,
}

/// What is needed of a process to judge it.
pub struct Proc<'a> {
    pub pid: u32,
    pub parent: Option<u32>,
    pub started_at: u64,
    pub name: &'a str,
    pub command_line: &'a str,
    pub facts: ProcFacts,
}

/// Where the chain of launchers stops: Windows' own processes.
const ROOTS: &[&str] = &[
    "explorer",
    "svchost",
    "services",
    "taskeng",
    "taskhostw",
    "wininit",
    "winlogon",
    "userinit",
    "sihost",
    "system",
];

/// Is this process a script running in the background? `me` is Vigil's own
/// PID: what Vigil runs itself isn't reported.
pub fn background_script(
    index: usize,
    procs: &[Proc<'_>],
    by_pid: &HashMap<u32, usize>,
    me: u32,
) -> Option<BackgroundScript> {
    judge(index, procs, by_pid, me, 0)
}

fn judge(
    index: usize,
    procs: &[Proc<'_>],
    by_pid: &HashMap<u32, usize>,
    me: u32,
    level: u32,
) -> Option<BackgroundScript> {
    let p = &procs[index];
    let script = script_of(p.name, p.command_line)?;

    let mut agent = None;
    let mut root: Option<String> = None;
    let mut parent: Option<String> = None;
    let mut window_above = false;
    let mut nested = false;
    let mut current = index;
    for _ in 0..32 {
        let child = &procs[current];
        // A recycled PID is not a parent.
        let Some(up) = child
            .parent
            .and_then(|pp| by_pid.get(&pp).copied())
            .filter(|&i| procs[i].pid != child.pid && procs[i].started_at <= child.started_at)
        else {
            break;
        };
        let a = &procs[up];
        if a.pid == me {
            return None;
        }
        let name = catalog::normalize(a.name);
        if let Some(found) = background::agent_named(&name, a.command_line) {
            agent = Some(found);
            break;
        }
        if ROOTS.contains(&name.as_str()) {
            root = Some(name);
            break;
        }
        window_above |= a.facts.window;
        // Only when nothing but scripts stands between the two: what a server
        // started by a batch file runs later is its own work.
        if parent.is_none() && level < 8 && interpreter(&name).is_some() {
            nested |= judge(up, procs, by_pid, me, level + 1).is_some();
        }
        // `cmd /c x.ps1`: name the program behind the interpreter.
        if parent.is_none() && interpreter(&name).is_none() {
            parent = Some(a.name.to_owned());
        }
        current = up;
    }

    let outside = p.facts.outside_user();
    let sure = outside || agent.is_some() || script.hidden;
    let root = root.as_deref();
    let desktop = matches!(root, Some("explorer" | "userinit" | "sihost" | "winlogon"));
    // An unreadable command line proves nothing by itself: it may be a prompt.
    let background = sure
        || !script.unreadable
            && !p.facts.window
            && !window_above
            // Opened from the desktop, it has a window; with Windows Terminal
            // as the default console that window belongs to another process.
            && !(desktop && parent.is_none());
    background.then(|| BackgroundScript {
        launcher: match (agent, parent, root) {
            (Some(a), ..) => Launcher::Agent(a),
            (None, Some(name), _) => Launcher::Program(name),
            (None, None, Some("svchost" | "taskeng" | "taskhostw")) => Launcher::ScheduledTask,
            (None, None, Some(_)) if desktop => Launcher::Desktop,
            (None, None, Some(name)) => Launcher::Program(name.to_owned()),
            (None, None, None) => Launcher::Unknown,
        },
        script,
        nested,
        sure,
    })
}

// ---------------------------------------------------------------- in words

/// Subjects of the Activity events ("bg-script:PowerShell:backup.ps1").
pub const EVENT_PREFIX: &str = "bg-script:";

impl BackgroundScript {
    /// The same script again has the same subject.
    pub fn subject(&self) -> String {
        let what = match (&self.script.file, &self.launcher) {
            (Some(file), _) => file.to_lowercase(),
            (None, Launcher::Agent(a)) => a.key().to_owned(),
            (None, Launcher::Program(p)) => p.to_lowercase(),
            (None, Launcher::ScheduledTask) => "task".to_owned(),
            (None, _) => "command".to_owned(),
        };
        format!("{EVENT_PREFIX}{}:{what}", self.script.interpreter)
    }

    pub fn title(&self) -> String {
        match &self.script.file {
            Some(file) => tr!(
                format!("Script run in the background: {file}"),
                format!("Script exécuté en arrière-plan\u{a0}: {file}")
            ),
            None => {
                let i = self.script.interpreter;
                tr!(
                    format!("{i} command run in the background"),
                    format!("Commande {i} exécutée en arrière-plan")
                )
            }
        }
    }

    /// Never the command line: it can hold a password, and the journal is
    /// written to disk.
    pub fn body(&self) -> String {
        let i = self.script.interpreter;
        let mut text = match &self.launcher {
            Launcher::Agent(a) => {
                let a = a.name();
                tr!(
                    format!("{i}, started by {a}."),
                    format!("{i}, lancé par {a}.")
                )
            }
            Launcher::ScheduledTask => tr!(
                format!("{i}, started by a scheduled task. See Windows' Task Scheduler to find or disable it."),
                format!("{i}, lancé par une tâche planifiée. Le Planificateur de tâches de Windows permet de la retrouver ou de la désactiver.")
            ),
            Launcher::Program(p) => tr!(
                format!("{i}, started without a window by {p}."),
                format!("{i}, lancé sans fenêtre par {p}.")
            ),
            Launcher::Desktop => tr!(
                format!("{i}, started hidden from the desktop or the Startup folder."),
                format!("{i}, lancé masqué depuis le Bureau ou le dossier Démarrage.")
            ),
            Launcher::Unknown => tr!(
                format!("{i}, started without a window by a program that has already closed."),
                format!("{i}, lancé sans fenêtre par un programme déjà fermé.")
            ),
        };
        if self.script.unreadable {
            text.push_str(tr!(
                " Windows only gives its name to an administrator.",
                " Windows ne donne son nom qu'à un administrateur."
            ));
        }
        text
    }
}

// ---------------------------------------------------------------- the watcher

struct Candidate {
    since: Instant,
    found: BackgroundScript,
}

/// Finds the scripts started since the last `poll`.
#[derive(Default)]
pub struct Watcher {
    /// Interpreters already judged (or waiting in `waiting`), while they live.
    known: HashSet<u32>,
    waiting: HashMap<u32, Candidate>,
}

impl Watcher {
    pub fn poll(&mut self) -> Vec<BackgroundScript> {
        self.poll_at(Instant::now(), std::process::id())
    }

    fn poll_at(&mut self, now: Instant, me: u32) -> Vec<BackgroundScript> {
        let list = crate::platform::process_list();
        let running: HashSet<u32> = list
            .iter()
            .filter(|p| interpreter(&catalog::normalize(&p.name)).is_some())
            .map(|p| p.pid)
            .collect();
        self.known.retain(|pid| running.contains(pid));
        let fresh: Vec<u32> = running.difference(&self.known).copied().collect();
        self.known.extend(&fresh);

        let mut out = Vec::new();
        // Ended before the second look: a named script did run.
        self.waiting.retain(|pid, c| {
            let alive = running.contains(pid);
            if !alive && c.found.script.file.is_some() {
                out.push(c.found.clone());
            }
            alive
        });
        if fresh.is_empty() && self.waiting.is_empty() {
            return out;
        }

        let parents: HashMap<u32, u32> = list.iter().map(|p| (p.pid, p.parent)).collect();
        let look: Vec<u32> = fresh.iter().chain(self.waiting.keys()).copied().collect();
        let verdicts = inspect(&look, &parents, me);
        for pid in fresh {
            let Some(found) = verdicts.get(&pid).filter(|f| !f.nested) else {
                continue;
            };
            if found.sure {
                out.push(found.clone());
            } else {
                // Its window may be about to open: look again next time.
                self.waiting.insert(
                    pid,
                    Candidate {
                        since: now,
                        found: found.clone(),
                    },
                );
            }
        }
        self.waiting.retain(|pid, c| {
            if c.since == now {
                return true;
            }
            match verdicts.get(pid) {
                None => false, // it has a window after all
                Some(found) => {
                    let long = now.duration_since(c.since) >= COMMAND_MIN;
                    if found.script.file.is_some() || long {
                        out.push(found.clone());
                        return false;
                    }
                    true
                }
            }
        });
        out
    }
}

/// Reads the command lines and windows of these processes and of those that
/// started them, and judges them.
fn inspect(pids: &[u32], parents: &HashMap<u32, u32>, me: u32) -> HashMap<u32, BackgroundScript> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut chain: HashSet<u32> = HashSet::new();
    for &pid in pids {
        let mut current = pid;
        for _ in 0..32 {
            if !chain.insert(current) {
                break;
            }
            match parents.get(&current) {
                Some(&up) if up != 0 => current = up,
                _ => break,
            }
        }
    }
    let wanted: Vec<Pid> = chain.iter().map(|&p| Pid::from_u32(p)).collect();
    let Ok(mut sys) = System::new() else {
        return HashMap::new();
    };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&wanted),
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .without_tasks(),
    );
    let read: Vec<(u32, u64, String, String)> = sys
        .processes()
        .iter()
        .filter(|(pid, _)| chain.contains(&pid.as_u32()))
        .map(|(pid, p)| {
            let cmd: Vec<_> = p.cmd().iter().map(|a| a.to_string_lossy()).collect();
            (
                pid.as_u32(),
                p.start_time(),
                p.name().to_string_lossy().into_owned(),
                cmd.join(" "),
            )
        })
        .collect();
    let ids: Vec<(u32, u64)> = read.iter().map(|(pid, at, ..)| (*pid, *at)).collect();
    let facts = crate::platform::FactsCache::default().facts(&ids);
    let procs: Vec<Proc<'_>> = read
        .iter()
        .map(|(pid, started_at, name, command_line)| Proc {
            pid: *pid,
            parent: parents.get(pid).copied(),
            started_at: *started_at,
            name,
            command_line,
            facts: facts.get(pid).copied().unwrap_or_default(),
        })
        .collect();
    let by_pid: HashMap<u32, usize> = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
    pids.iter()
        .filter_map(|pid| {
            let i = *by_pid.get(pid)?;
            Some((*pid, background_script(i, &procs, &by_pid, me)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::Account;

    fn file(exe: &str, cmd: &str) -> Option<String> {
        script_of(exe, cmd).expect("a script").file
    }

    #[test]
    fn finds_the_script_s_name() {
        for (exe, cmd, want) in [
            (
                "powershell.exe",
                r#"powershell.exe -NoProfile -File "C:\My Scripts\my backup.ps1" -Full"#,
                "my backup.ps1",
            ),
            // sysinfo gives the arguments without their quotes.
            (
                "powershell.exe",
                r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe -File C:\My Scripts\my backup.ps1",
                "my backup.ps1",
            ),
            ("pwsh.exe", "pwsh.exe -File backup.PS1", "backup.PS1"),
            (
                "powershell.exe",
                r#"powershell.exe -Command "& 'C:\jobs\clean.ps1'""#,
                "clean.ps1",
            ),
            (
                "cmd.exe",
                r#"C:\WINDOWS\system32\cmd.exe /c ""C:\jobs\nightly copy.bat" ""#,
                "nightly copy.bat",
            ),
            ("cmd.exe", "cmd /c backup.cmd", "backup.cmd"),
            (
                "wscript.exe",
                r#""C:\Windows\System32\WScript.exe" "C:\é\inventaire.vbs""#,
                "inventaire.vbs",
            ),
            ("pythonw.exe", r"pythonw.exe C:\tools\sync.pyw", "sync.pyw"),
        ] {
            assert_eq!(file(exe, cmd).as_deref(), Some(want), "{cmd}");
        }
        assert_eq!(file("cmd.exe", "cmd.exe /d /s /c ipconfig"), None);
        assert!(script_of("cmd.exe", "").unwrap().unreadable);
    }

    #[test]
    fn a_prompt_is_not_a_script() {
        for (exe, cmd) in [
            ("powershell.exe", "powershell.exe"),
            (
                "powershell.exe",
                "powershell.exe -NoLogo -ExecutionPolicy Bypass",
            ),
            (
                "pwsh.exe",
                r#"pwsh.exe -noexit -command "try { . \"shellIntegration.ps1\" } catch {}""#,
            ),
            ("cmd.exe", r"C:\Windows\System32\cmd.exe"),
            ("cmd.exe", r"cmd.exe /k vcvars64.bat"),
            ("python.exe", "python.exe"),
            ("python.exe", ""),
            ("notepad.exe", "notepad.exe backup.ps1"),
        ] {
            assert_eq!(script_of(exe, cmd), None, "{cmd}");
        }
        for cmd in [
            "powershell.exe -w hidden -enc SQBFAFgA",
            "powershell.exe -WindowStyle Hidden -c Start-Sleep 5",
        ] {
            assert!(script_of("powershell.exe", cmd).unwrap().hidden, "{cmd}");
        }
    }

    const ME: u32 = 999;

    /// pid, parent, name, command line, visible window, service session
    type P<'a> = (u32, u32, &'a str, &'a str, bool, bool);

    fn judge_last(list: &[P<'_>]) -> Option<BackgroundScript> {
        let procs: Vec<Proc<'_>> = list
            .iter()
            .map(|&(pid, parent, name, command_line, window, service)| Proc {
                pid,
                parent: Some(parent),
                started_at: pid as u64,
                name,
                command_line,
                facts: ProcFacts {
                    session: Some(if service { 0 } else { 1 }),
                    account: if service {
                        Account::System
                    } else {
                        Account::User
                    },
                    window,
                },
            })
            .collect();
        let by_pid = procs.iter().enumerate().map(|(i, p)| (p.pid, i)).collect();
        background_script(procs.len() - 1, &procs, &by_pid, ME)
    }

    const EXPLORER: P<'_> = (10, 1, "explorer.exe", "", true, false);
    const SVCHOST: P<'_> = (5, 1, "svchost.exe", "", false, true);
    const PS1: &str = r"powershell.exe -File C:\jobs\a.ps1";

    #[test]
    fn tells_who_started_it() {
        let launcher = |list: &[P<'_>]| judge_last(list).map(|b| b.launcher);
        assert_eq!(
            launcher(&[SVCHOST, (20, 5, "powershell.exe", PS1, false, false)]),
            Some(Launcher::ScheduledTask)
        );
        assert_eq!(
            launcher(&[
                (6, 1, "services.exe", "", false, true),
                (7, 6, "IntuneManagementExtension.exe", "", false, true),
                (8, 7, "AgentExecutor.exe", "", false, true),
                (20, 8, "powershell.exe", "", false, true),
            ]),
            Some(Launcher::Agent(Activity::Intune))
        );
        // A program with no window (in the tray, or a helper).
        assert_eq!(
            launcher(&[
                EXPLORER,
                (15, 10, "Sync.exe", "", false, false),
                (20, 15, "cmd.exe", r"cmd.exe /c C:\jobs\a.bat", false, false),
            ]),
            Some(Launcher::Program("Sync.exe".into()))
        );
        // Hidden on purpose, whatever is on screen.
        assert_eq!(
            launcher(&[
                EXPLORER,
                (20, 10, "wscript.exe", r"wscript.exe C:\a.vbs", false, false)
            ]),
            Some(Launcher::Desktop)
        );
        assert_eq!(
            launcher(&[
                EXPLORER,
                (15, 10, "WINWORD.EXE", "", true, false),
                (
                    20,
                    15,
                    "powershell.exe",
                    "powershell.exe -w hidden -c iex",
                    false,
                    false
                ),
            ]),
            Some(Launcher::Program("WINWORD.EXE".into()))
        );
    }

    #[test]
    fn leaves_the_person_s_own_consoles_alone() {
        // Double-clicked, its window held by Windows Terminal.
        assert_eq!(
            judge_last(&[
                EXPLORER,
                (20, 10, "cmd.exe", r"cmd.exe /c C:\a.bat", false, false)
            ]),
            None
        );
        // Run in a terminal or an editor.
        assert_eq!(
            judge_last(&[
                EXPLORER,
                (15, 10, "WindowsTerminal.exe", "", true, false),
                (16, 15, "pwsh.exe", "pwsh.exe", false, false),
                (20, 16, "powershell.exe", PS1, false, false),
            ]),
            None
        );
        // A scheduled task with a visible console.
        assert_eq!(
            judge_last(&[SVCHOST, (20, 5, "powershell.exe", PS1, true, false)]),
            None
        );
        // Nothing known of it but its name.
        assert_eq!(judge_last(&[(20, 1, "cmd.exe", "", false, false)]), None);
        // Vigil's own.
        assert_eq!(
            judge_last(&[
                (ME, 1, "Vigil.exe", "", false, false),
                (
                    1000,
                    ME,
                    "powershell.exe",
                    "powershell.exe -w hidden -c x",
                    false,
                    false
                ),
            ]),
            None
        );
    }

    #[test]
    fn a_script_started_by_a_script_is_part_of_it() {
        let b = judge_last(&[
            SVCHOST,
            (20, 5, "cmd.exe", r"cmd.exe /c C:\jobs\a.bat", false, false),
            (30, 20, "powershell.exe", PS1, false, false),
        ])
        .unwrap();
        assert!(b.nested);
        assert_eq!(b.launcher, Launcher::ScheduledTask);

        // Started later by a program that a script had launched: its own work.
        let b = judge_last(&[
            SVCHOST,
            (
                20,
                5,
                "cmd.exe",
                r"cmd.exe /c C:\jobs\start.bat",
                false,
                false,
            ),
            (30, 20, "server.exe", "", false, false),
            (40, 30, "powershell.exe", PS1, false, false),
        ])
        .unwrap();
        assert!(!b.nested);
        assert_eq!(b.launcher, Launcher::Program("server.exe".into()));
    }

    /// The whole path on a real process: this test is the only check of the
    /// Windows calls (process list, command line, windows), run by the CI.
    #[cfg(windows)]
    #[test]
    fn catches_a_real_script() {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let dir = std::env::temp_dir().join(format!("vigil scripts {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bat = dir.join("nightly copy.bat");
        std::fs::write(&bat, "@ping -n 8 127.0.0.1 >nul\r\n").unwrap();
        let ps1 = dir.join("inventory.ps1");
        std::fs::write(&ps1, "Start-Sleep -Seconds 7\r\n").unwrap();

        let mut watcher = Watcher::default();
        // Another PID than this test's: it is the launcher, not Vigil.
        let mut found = watcher.poll_at(Instant::now(), 0);
        found.clear();
        let mut a = std::process::Command::new("cmd")
            .arg("/c")
            .arg(&bat)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let mut b = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&ps1)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(500));
            found.extend(watcher.poll_at(Instant::now(), 0));
        }
        let _ = a.kill();
        let _ = b.kill();
        let _ = (a.wait(), b.wait());
        let _ = std::fs::remove_dir_all(&dir);
        let names: Vec<_> = found.iter().filter_map(|f| f.script.file.clone()).collect();
        assert_eq!(
            names.iter().filter(|n| *n == "nightly copy.bat").count(),
            1,
            "{found:?}"
        );
        assert_eq!(
            names.iter().filter(|n| *n == "inventory.ps1").count(),
            1,
            "{found:?}"
        );
    }
}
