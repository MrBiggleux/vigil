//! Remote access to this PC: who is (or was) controlling it from elsewhere.
//!
//! The point is to know it even when the person sitting in front of the PC
//! doesn't: a remote desktop session opened in the background, a support
//! technician (or someone else) taking control with TeamViewer or AnyDesk.
//!
//! Three kinds of evidence, none of which needs administrator rights:
//! - **live**: the processes a tool starts only while someone is connected
//!   (TeamViewer's `TeamViewer_Desktop.exe`, Chrome Remote Desktop's
//!   `remoting_desktop.exe`…), and Windows' own sessions (a Remote Desktop
//!   session is a session whose protocol is RDP);
//! - **history**: the tools' own logs of incoming connections (TeamViewer's
//!   `Connections_incoming.txt`, AnyDesk's `connection_trace.txt`) and
//!   Windows' Remote Desktop log;
//! - **installed**: the tools' background services, to say what Vigil can
//!   and can't see.
//!
//! Collection lives in `windows.rs`; everything here is plain parsing, tested
//! anywhere. The names of the people connecting stay on the PC: the AI
//! assistant only gets the tool, the times and the kind of session.

#[cfg(windows)]
mod windows;

use serde::Serialize;

use crate::tr;

#[cfg(test)]
mod tests;

/// The remote access tools Vigil recognises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    /// Windows' Remote Desktop (RDP).
    RemoteDesktop,
    TeamViewer,
    AnyDesk,
    /// Windows' Quick Assist.
    QuickAssist,
    /// Windows' older Remote Assistance (msra.exe).
    RemoteAssistance,
    ChromeRemoteDesktop,
    RustDesk,
    /// ConnectWise ScreenConnect (often used by IT support).
    ScreenConnect,
}

impl Tool {
    pub fn key(self) -> &'static str {
        match self {
            Tool::RemoteDesktop => "rdp",
            Tool::TeamViewer => "teamviewer",
            Tool::AnyDesk => "anydesk",
            Tool::QuickAssist => "quickassist",
            Tool::RemoteAssistance => "msra",
            Tool::ChromeRemoteDesktop => "chrome-remote-desktop",
            Tool::RustDesk => "rustdesk",
            Tool::ScreenConnect => "screenconnect",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::RemoteDesktop => tr!("Remote Desktop", "Bureau à distance"),
            Tool::TeamViewer => "TeamViewer",
            Tool::AnyDesk => "AnyDesk",
            Tool::QuickAssist => tr!("Quick Assist", "Assistance rapide"),
            Tool::RemoteAssistance => tr!("Remote Assistance", "Assistance à distance"),
            Tool::ChromeRemoteDesktop => tr!("Chrome Remote Desktop", "Bureau à distance Chrome"),
            Tool::RustDesk => "RustDesk",
            Tool::ScreenConnect => "ScreenConnect",
        }
    }

    /// For the AI (always English).
    pub fn english(self) -> &'static str {
        match self {
            Tool::RemoteDesktop => "Windows Remote Desktop (RDP)",
            Tool::TeamViewer => "TeamViewer",
            Tool::AnyDesk => "AnyDesk",
            Tool::QuickAssist => "Windows Quick Assist",
            Tool::RemoteAssistance => "Windows Remote Assistance",
            Tool::ChromeRemoteDesktop => "Chrome Remote Desktop",
            Tool::RustDesk => "RustDesk",
            Tool::ScreenConnect => "ConnectWise ScreenConnect",
        }
    }
}

// ---------- Live ----------

/// A process, as the sampler sees it.
#[derive(Debug, Clone, Copy)]
pub struct Proc<'a> {
    pub pid: u32,
    pub name: &'a str,
    pub command_line: &'a str,
}

/// Someone is connected right now (or, for `sure == false`, a tool that is
/// only open: Quick Assist runs on both sides and before anyone connects).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub tool: Tool,
    /// Tells sessions apart: the tool, and the Windows session for RDP.
    pub key: String,
    /// The Windows account used (RDP), when known.
    pub account: Option<String>,
    /// Where from: the client's address and computer name (RDP).
    pub from: Option<String>,
    /// How Vigil knows (the process or the session), for the details.
    pub evidence: String,
    pub sure: bool,
}

/// A process that only runs while a session is on: (tool, process name,
/// what must be in its command line, sure).
const SIGNS: &[(Tool, &str, &str, bool)] = &[
    // Started by TeamViewer's service in the controlled desktop, for the
    // duration of an incoming session.
    (Tool::TeamViewer, "teamviewer_desktop.exe", "", true),
    // One per remote session on the host side; remoting_host.exe is the
    // always-running daemon.
    (Tool::ChromeRemoteDesktop, "remoting_desktop.exe", "", true),
    // The connection manager window RustDesk opens when someone connects.
    (Tool::RustDesk, "rustdesk.exe", "--cm", true),
    // The client side of a ScreenConnect session (the service is
    // ScreenConnect.ClientService.exe).
    (
        Tool::ScreenConnect,
        "screenconnect.windowsclient.exe",
        "",
        true,
    ),
    (Tool::QuickAssist, "quickassist.exe", "", false),
    (Tool::RemoteAssistance, "msra.exe", "", false),
];

/// The background services of the tools: installed and ready to accept a
/// connection.
const SERVICES: &[(Tool, &str)] = &[
    (Tool::TeamViewer, "teamviewer.exe"),
    (Tool::TeamViewer, "teamviewer_service.exe"),
    (Tool::AnyDesk, "anydesk.exe"),
    (Tool::ChromeRemoteDesktop, "remoting_host.exe"),
    (Tool::RustDesk, "rustdesk.exe"),
    (Tool::ScreenConnect, "screenconnect.clientservice.exe"),
];

/// Sessions seen in the process list: one per tool.
pub fn from_processes(procs: &[Proc]) -> Vec<Live> {
    let mut out: Vec<Live> = Vec::new();
    for p in procs {
        let name = p.name.to_ascii_lowercase();
        for (tool, process, arg, sure) in SIGNS {
            if name == *process
                && (arg.is_empty() || p.command_line.contains(arg))
                && !out.iter().any(|l| l.tool == *tool)
            {
                out.push(Live {
                    tool: *tool,
                    key: tool.key().to_owned(),
                    account: None,
                    from: None,
                    evidence: tr!(
                        format!("process {} (PID {})", p.name, p.pid),
                        format!("processus {} (PID {})", p.name, p.pid)
                    ),
                    sure: *sure,
                });
            }
        }
    }
    out
}

/// The tools whose service runs (installed, ready to accept a connection).
pub fn installed(procs: &[Proc]) -> Vec<Tool> {
    let mut out: Vec<Tool> = Vec::new();
    for p in procs {
        let name = p.name.to_ascii_lowercase();
        for (tool, process) in SERVICES {
            if name == *process && !out.contains(tool) {
                out.push(*tool);
            }
        }
    }
    out.sort();
    out
}

/// A Windows session (WTS).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WinSession {
    pub id: u32,
    pub user: String,
    pub domain: String,
    /// Its protocol is RDP (a Remote Desktop client is connected to it).
    pub rdp: bool,
    /// WTSActive: someone is connected and using it.
    pub active: bool,
    pub client_address: Option<String>,
    pub client_name: Option<String>,
}

/// Remote Desktop sessions in use now.
pub fn from_sessions(sessions: &[WinSession]) -> Vec<Live> {
    sessions
        .iter()
        .filter(|s| s.rdp && s.active)
        .map(|s| {
            let from = match (&s.client_name, &s.client_address) {
                (Some(n), Some(a)) => Some(format!("{n} ({a})")),
                (Some(n), None) => Some(n.clone()),
                (None, Some(a)) => Some(a.clone()),
                (None, None) => None,
            };
            Live {
                tool: Tool::RemoteDesktop,
                key: format!("rdp:{}", s.id),
                account: (!s.user.is_empty()).then(|| {
                    if s.domain.is_empty() {
                        s.user.clone()
                    } else {
                        format!("{}\\{}", s.domain, s.user)
                    }
                }),
                from,
                evidence: tr!(
                    format!("Windows session {} (RDP)", s.id),
                    format!("session Windows {} (RDP)", s.id)
                ),
                sure: true,
            }
        })
        .collect()
}

/// Everything happening now.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    pub live: Vec<Live>,
    pub installed: Vec<Tool>,
}

/// Reads the live evidence (Windows sessions; processes come from the
/// sampler).
pub fn now(procs: &[Proc]) -> Now {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut live = from_processes(procs);
    #[cfg(windows)]
    live.extend(from_sessions(&windows::sessions()));
    Now {
        live,
        installed: installed(procs),
    }
}

// ---------- History ----------

/// A local date and time as a log writes it (no time zone); the caller turns
/// it into Unix ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionKind {
    /// Screen and control (or screen only).
    Control,
    FileTransfer,
    /// Refused (AnyDesk: rejected by the user or a wrong password).
    Refused,
    Other,
}

impl SessionKind {
    pub fn text(self) -> &'static str {
        match self {
            SessionKind::Control => tr!("remote control", "contrôle à distance"),
            SessionKind::FileTransfer => tr!("file transfer", "transfert de fichiers"),
            SessionKind::Refused => tr!("refused", "refusée"),
            SessionKind::Other => tr!("connection", "connexion"),
        }
    }
}

/// A past incoming connection, from a log.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Past {
    pub tool: Tool,
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
    /// The other side: a name and/or the tool's ID.
    pub who: Option<String>,
    /// The Windows account it reached.
    pub account: Option<String>,
    /// An address (RDP).
    pub from: Option<String>,
    pub kind: SessionKind,
    /// Accepted how (AnyDesk: "by the user", "with the unattended password").
    pub how: Option<String>,
}

/// "123456789" → "123 456 789" (as the tools show their IDs).
fn spaced_id(id: &str) -> String {
    let id = id.trim();
    if !id.chars().all(|c| c.is_ascii_digit()) || id.len() < 7 {
        return id.to_owned();
    }
    let mut out = String::new();
    let first = id.len() % 3;
    for (i, c) in id.chars().enumerate() {
        if i > 0 && (i + 3 - first).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// TeamViewer's `Connections_incoming.txt`, one connection per line, written
/// when it ends, tab-separated: partner ID, partner name, start, end
/// (`dd-MM-yyyy HH:mm:ss`, local time), Windows account, type
/// (RemoteControl, FileTransfer…), session GUID.
pub fn parse_teamviewer(text: &str, to_ms: &dyn Fn(LocalTime) -> Option<u64>) -> Vec<Past> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').map(str::trim).collect();
            if f.len() < 4 {
                return None;
            }
            let started_ms = dmy(f[2]).and_then(to_ms)?;
            let ended_ms = dmy(f[3]).and_then(to_ms);
            let id = (!f[0].is_empty()).then(|| spaced_id(f[0]));
            let name = f.get(1).filter(|n| !n.is_empty() && **n != f[0]);
            let who = match (name, id) {
                (Some(n), Some(i)) => Some(format!("{n} (ID {i})")),
                (Some(n), None) => Some((*n).to_owned()),
                (None, Some(i)) => Some(format!("ID {i}")),
                (None, None) => None,
            };
            let kind = match f.get(5).map(|k| k.to_ascii_lowercase()) {
                Some(k) if k.contains("remotecontrol") || k.contains("presentation") => {
                    SessionKind::Control
                }
                Some(k) if k.contains("filetransfer") => SessionKind::FileTransfer,
                Some(_) => SessionKind::Other,
                None => SessionKind::Control,
            };
            Some(Past {
                tool: Tool::TeamViewer,
                started_ms,
                ended_ms: ended_ms.filter(|e| *e >= started_ms),
                who,
                account: f.get(4).filter(|a| !a.is_empty()).map(|a| (*a).to_owned()),
                from: None,
                kind,
                how: None,
            })
        })
        .collect()
}

/// "01-12-2026 10:42:10" (or with slashes or dots).
fn dmy(s: &str) -> Option<LocalTime> {
    let (date, time) = s.trim().split_once(' ')?;
    let d: Vec<u32> = date
        .split(['-', '/', '.'])
        .filter_map(|v| v.parse().ok())
        .collect();
    let t: Vec<u32> = time.split(':').filter_map(|v| v.parse().ok()).collect();
    if d.len() != 3 || t.len() < 2 {
        return None;
    }
    // dd-MM-yyyy; a year first means yyyy-MM-dd.
    let (year, month, day) = if d[0] > 31 {
        (d[0], d[1], d[2])
    } else {
        (d[2], d[1], d[0])
    };
    valid(LocalTime {
        year: year as i32,
        month,
        day,
        hour: t[0],
        minute: t[1],
        second: t.get(2).copied().unwrap_or(0),
    })
}

fn valid(t: LocalTime) -> Option<LocalTime> {
    ((1..=12).contains(&t.month)
        && (1..=31).contains(&t.day)
        && t.hour < 24
        && t.minute < 60
        && t.second < 61
        && t.year > 2000)
        .then_some(t)
}

/// AnyDesk's `connection_trace.txt`, one line per incoming connection,
/// written when it starts, separated by runs of spaces or tabs:
/// `Incoming   2026-12-01, 10:12   User   123456789   123456789`. The third
/// field says how it was accepted: `User` (clicked Accept), `Passwd` (the
/// unattended-access password), `Token` (a saved login), `REJECTED`.
pub fn parse_anydesk(text: &str, to_ms: &dyn Fn(LocalTime) -> Option<u64>) -> Vec<Past> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let rest = line.strip_prefix("Incoming")?;
            let words: Vec<&str> = rest.split_whitespace().collect();
            // "2026-12-01," "10:12" how id [id]
            if words.len() < 4 {
                return None;
            }
            let date = words[0].trim_end_matches(',');
            let at = dmy(&format!("{date} {}", words[1])).and_then(to_ms)?;
            let how_raw = words[2];
            let (kind, how) = match how_raw.to_ascii_lowercase().as_str() {
                "rejected" => (SessionKind::Refused, None),
                "user" => (SessionKind::Control, Some(tr!("accepted on this PC", "acceptée sur ce PC"))),
                "passwd" => (
                    SessionKind::Control,
                    Some(tr!("with the unattended-access password, nobody had to accept", "avec le mot de passe d'accès sans surveillance, sans que personne n'accepte")),
                ),
                "token" => (
                    SessionKind::Control,
                    Some(tr!("with a saved login, nobody had to accept", "avec une connexion mémorisée, sans que personne n'accepte")),
                ),
                _ => (SessionKind::Other, None),
            };
            Some(Past {
                tool: Tool::AnyDesk,
                started_ms: at,
                ended_ms: None,
                who: Some(format!("ID {}", spaced_id(words[3]))),
                account: None,
                from: None,
                kind,
                how: how.map(str::to_owned),
            })
        })
        .collect()
}

/// Windows' Remote Desktop log (TerminalServices-LocalSessionManager/
/// Operational, `wevtutil … /f:xml`): 21 logon and 25 reconnection start a
/// session, 24 disconnection and 23 logoff end it. `Address` is the client's
/// ("LOCAL" for the console: not remote).
pub fn parse_rdp(xml: &str) -> Vec<Past> {
    let mut events: Vec<(u64, u32, String, String, String)> = xml
        .split("<Event ")
        .skip(1)
        .filter_map(|ev| {
            let id = between(ev, "<EventID", "</EventID>")
                .and_then(|s| s.rsplit('>').next())
                .and_then(|v| v.trim().parse::<u32>().ok())?;
            let t = crate::health::eventlog::times(ev).into_iter().next()?;
            Some((
                t,
                id,
                between(ev, "<User>", "</User>").unwrap_or("").to_owned(),
                between(ev, "<SessionID>", "</SessionID>")
                    .unwrap_or("")
                    .to_owned(),
                between(ev, "<Address>", "</Address>")
                    .unwrap_or("")
                    .to_owned(),
            ))
        })
        .collect();
    events.sort_by_key(|e| e.0);
    let mut out: Vec<Past> = Vec::new();
    // Open sessions by session id: index in `out`.
    let mut open: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (t, id, user, session, address) in events {
        match id {
            21 | 25 => {
                let address = address.trim();
                if address.is_empty() || address.eq_ignore_ascii_case("LOCAL") {
                    continue;
                }
                open.insert(session, out.len());
                out.push(Past {
                    tool: Tool::RemoteDesktop,
                    started_ms: t,
                    ended_ms: None,
                    who: None,
                    account: (!user.is_empty()).then_some(user),
                    from: Some(address.to_owned()),
                    kind: SessionKind::Control,
                    how: None,
                });
            }
            23 | 24 => {
                if let Some(i) = open.remove(&session) {
                    out[i].ended_ms = Some(t);
                }
            }
            _ => {}
        }
    }
    out
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = s.find(open)? + open.len();
    let end = s[start..].find(close)? + start;
    Some(s[start..end].trim())
}

/// The logs' raw text (collected on Windows).
#[derive(Debug, Default, Clone)]
pub struct Logs {
    pub teamviewer: Option<String>,
    pub anydesk: Option<String>,
    pub rdp: String,
}

/// Reads the tools' logs (a second or so: off the UI thread). `None` for a
/// tool whose log doesn't exist.
pub fn logs() -> Logs {
    #[cfg(windows)]
    {
        windows::logs()
    }
    #[cfg(not(windows))]
    {
        Logs::default()
    }
}

/// When the logs last changed (cheap: checked every few seconds).
pub fn logs_changed_ms() -> u64 {
    #[cfg(windows)]
    {
        windows::logs_changed_ms()
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Every past connection in the logs, oldest first.
pub fn history(logs: &Logs, to_ms: &dyn Fn(LocalTime) -> Option<u64>) -> Vec<Past> {
    let mut out = Vec::new();
    if let Some(t) = &logs.teamviewer {
        out.extend(parse_teamviewer(t, to_ms));
    }
    if let Some(a) = &logs.anydesk {
        out.extend(parse_anydesk(a, to_ms));
    }
    out.extend(parse_rdp(&logs.rdp));
    out.sort_by_key(|p| p.started_ms);
    out
}

/// The same connection seen live and in a log: same tool, starts close.
pub fn same(live_started_ms: u64, tool: Tool, past: &Past) -> bool {
    past.tool == tool && past.started_ms.abs_diff(live_started_ms) <= 3 * 60_000
}
