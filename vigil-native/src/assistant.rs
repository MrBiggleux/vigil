//! The AI assistant: its own window, in its own process, started when the
//! assistant is asked for and gone when it is closed. The process is this
//! same executable run with `--assistant` (Vigil ships as one file); built
//! without the `assistant` feature, a `vigil-assistant` executable next to
//! this one. This window keeps no web view; the assistant's web view (the same
//! React panel as the web version) lives and dies with that process, so its
//! memory is given back as soon as the window closes.
//!
//! One JSON object per line over the child's stdin / stdout; see
//! `vigil-assistant/src/protocol.rs`. Only one assistant at a time: a second
//! request goes to the open window and brings it to the front. When Vigil
//! quits, the child's stdin closes and it quits too.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;

use serde_json::{json, Value};
use slint::ComponentHandle;
use vigil_core::Report;

use crate::AppWindow;

const CLOSED: i32 = 0;
const OPENING: i32 = 1;
const OPEN: i32 = 2;

#[derive(Default)]
struct Assistant {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    /// Bumped at each start, so a late "closed" from an old child is ignored.
    generation: u64,
}

thread_local! {
    /// Fingerprint of each page context last sent, to send only what changed.
    static SENT: RefCell<std::collections::HashMap<&'static str, u64>> = RefCell::default();
    static ASSISTANT: RefCell<Assistant> = RefCell::default();
    static LAST_REPORT: RefCell<Option<Arc<Report>>> = const { RefCell::new(None) };
}

/// The first argument that turns this executable into the assistant's window.
pub const ARG: &str = "--assistant";

/// The program to start, and its first arguments.
fn exe() -> Option<(PathBuf, Vec<&'static str>)> {
    let me = std::env::current_exe().ok()?;
    if cfg!(feature = "assistant") {
        return Some((me, vec![ARG]));
    }
    let name = if cfg!(windows) {
        "vigil-assistant.exe"
    } else {
        "vigil-assistant"
    };
    let path = me.parent()?.join(name);
    path.exists().then_some((path, Vec::new()))
}

fn set_state(ui: &AppWindow, state: i32) {
    if ui.get_assistant_state() != state {
        ui.set_assistant_state(state);
    }
}

/// Writes one message; a broken pipe means the window is gone.
fn send(a: &mut Assistant, msg: &Value) -> bool {
    let Some(stdin) = a.stdin.as_mut() else {
        return false;
    };
    let ok = writeln!(stdin, "{msg}")
        .and_then(|()| stdin.flush())
        .is_ok();
    if !ok {
        a.stdin = None;
    }
    ok
}

/// Starts the window if needed (with the latest report), then sends `msg`.
fn deliver(ui: &AppWindow, msg: Value) {
    let mut spawned = false;
    ASSISTANT.with(|cell| {
        let mut a = cell.borrow_mut();
        if a.stdin.is_some() && send(&mut a, &msg) {
            return;
        }
        if let Some(mut old) = a.child.take() {
            let _ = old.kill();
            let _ = old.wait();
        }
        let Some((path, first)) = exe() else {
            let _ = notify_rust::Notification::new()
                .summary(vigil_core::tr!("AI assistant", "Assistant IA"))
                .body(vigil_core::tr!(
                    "The assistant's window (vigil-assistant) is missing next to Vigil.",
                    "La fenêtre de l'assistant (vigil-assistant) est introuvable à côté de Vigil."
                ))
                .show();
            return;
        };
        let dark = ui.global::<crate::Theme>().get_dark();
        let mut cmd = Command::new(path);
        cmd.args(first)
            .arg("--lang")
            .arg(if vigil_core::i18n::is_fr() {
                "fr"
            } else {
                "en"
            })
            .arg("--theme")
            .arg(if dark { "dark" } else { "light" })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(dir) = crate::platform::data_dir() {
            cmd.arg("--data-dir").arg(dir);
        }
        if crate::mock::enabled() {
            cmd.arg("--mock");
        }
        let Ok(mut child) = cmd.spawn() else {
            set_state(ui, CLOSED);
            return;
        };
        a.generation += 1;
        let generation = a.generation;
        a.stdin = child.stdin.take();
        if let Some(out) = child.stdout.take() {
            let ui = ui.as_weak();
            let _ = std::thread::Builder::new()
                .name("assistant-out".into())
                .spawn(move || read(out, ui, generation));
        }
        a.child = Some(child);
        set_state(ui, OPENING);
        // The report first, so the very first question has data.
        if let Some(r) = LAST_REPORT.with(|l| l.borrow().clone()) {
            send(&mut a, &report_msg(&r));
        }
        send(&mut a, &msg);
        SENT.with(|s| s.borrow_mut().clear());
        spawned = true;
    });
    // A new window: what the pages already hold goes to it (outside the
    // borrow above, since publishing sends through it).
    if spawned {
        publish_all();
    }
}

/// Is the assistant's window running?
pub fn is_open() -> bool {
    ASSISTANT.with(|cell| cell.borrow().stdin.is_some())
}

/// A page's data for the AI context (Services, Updates, Storage, System info,
/// Timeline, Weekly report, Activity, Memory optimizer), in the same JSON as
/// the Tauri commands return, so the assistant builds the same prompt as the
/// web version. Built only while the window is open, sent only when changed.
pub fn context(section: &'static str, build: impl FnOnce() -> Value) {
    if !is_open() {
        return;
    }
    let data = build();
    let text = data.to_string();
    let print = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        h.finish()
    };
    if SENT.with(|s| s.borrow_mut().insert(section, print)) == Some(print) {
        return;
    }
    let msg = json!({ "type": "context", "section": section, "data": data });
    ASSISTANT.with(|cell| {
        send(&mut cell.borrow_mut(), &msg);
    });
}

/// Every page publishes what it holds (a new window).
fn publish_all() {
    crate::services::publish_context();
    crate::updates::publish_context();
    crate::storage::publish_context();
    crate::sysinfo::publish_context();
    crate::crashes::publish_context();
    crate::pages::publish_context();
}

/// The child's messages, until it exits.
fn read(out: std::process::ChildStdout, ui: slint::Weak<AppWindow>, generation: u64) {
    for line in BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match msg["type"].as_str() {
            Some("ready") => {
                let _ = ui.upgrade_in_event_loop(|ui| set_state(&ui, OPEN));
            }
            Some("native") => {
                // A page to show: the assistant links to Vigil's pages.
                if let Some(view) = msg["request"]["navigate"].as_str().map(str::to_owned) {
                    let _ = ui.upgrade_in_event_loop(move |ui| {
                        ui.invoke_navigate(view.into());
                        crate::show_window();
                    });
                }
            }
            _ => {}
        }
    }
    let _ = ui.upgrade_in_event_loop(move |ui| {
        ASSISTANT.with(|cell| {
            let mut a = cell.borrow_mut();
            if a.generation != generation {
                return;
            }
            a.stdin = None;
            if let Some(mut child) = a.child.take() {
                let _ = child.wait();
            }
        });
        set_state(&ui, CLOSED);
    });
}

fn report_msg(r: &Report) -> Value {
    json!({ "type": "report", "report": r })
}

/// Shows the assistant (or its settings).
pub fn open(ui: &AppWindow, settings: bool) {
    deliver(
        ui,
        json!({ "type": "open", "settings": settings, "view": ui.get_view().as_str() }),
    );
}

/// The page on screen changed: the assistant's suggestions and context follow.
pub fn view(view: &str) {
    if !is_open() {
        return;
    }
    let msg = json!({ "type": "view", "view": view });
    ASSISTANT.with(|cell| {
        send(&mut cell.borrow_mut(), &msg);
    });
}

/// A question from a page; empty fields are left out.
pub fn ask(ui: &AppWindow, view: &str, app_key: &str, question: &str) {
    let mut msg = json!({ "type": "ask", "view": view });
    if !app_key.is_empty() {
        msg["appKey"] = json!(app_key);
    }
    if !question.is_empty() {
        msg["question"] = json!(question);
    }
    deliver(ui, msg);
}

/// "Ask AI about this service": the assistant presents it.
pub fn ask_service(ui: &AppWindow, name: &str) {
    deliver(
        ui,
        json!({ "type": "ask", "view": "services", "serviceName": name }),
    );
}

/// "Ask AI" on an insight: the assistant words the question in its language.
pub fn ask_insight(ui: &AppWindow, title: &str, detail: &str) {
    deliver(
        ui,
        json!({ "type": "ask", "view": "insights", "insight": { "title": title, "detail": detail } }),
    );
}

/// Every report: kept for the next opening, and sent while the window is open
/// (serialised only then).
pub fn on_report(r: &Arc<Report>) {
    LAST_REPORT.with(|l| *l.borrow_mut() = Some(Arc::clone(r)));
    ASSISTANT.with(|cell| {
        let mut a = cell.borrow_mut();
        if a.stdin.is_some() {
            send(&mut a, &report_msg(r));
        }
    });
}

/// Vigil quits: the assistant goes with it.
pub fn quit() {
    ASSISTANT.with(|cell| {
        let mut a = cell.borrow_mut();
        let _ = send(&mut a, &json!({ "type": "quit" }));
        // Closing stdin ends it too, should the message not get through.
        a.stdin = None;
        a.child = None;
    });
}
