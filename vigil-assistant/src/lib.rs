//! Vigil's AI assistant window, for the native version.
//!
//! The native app has no web view; the assistant (Markdown answers streamed
//! as they come) reuses the React panel of the web version instead, in this
//! separate process that the native app starts when the assistant is asked
//! for. Closing the window ends the process: the web view's memory goes back
//! to the system, all of it.
//!
//! Talks with the native app over standard input and output, one JSON object
//! per line (see `protocol` below), and with the page over wry's IPC. API keys
//! stay in Rust (`vigil-ai`), as in the Tauri version.
//!
//! A library: the native app links it and starts *itself* with `--assistant`
//! (one executable to ship), which calls [`run`]. The `vigil-assistant`
//! binary is the same thing on its own, for development.

mod assets;
mod mock;
mod protocol;

use std::borrow::Cow;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::WindowBuilder;
use vigil_ai::{Ai, ChatEvent, ChatRequest, LoginEvent, ProviderKind};
use wry::http::{header, Request, Response};
use wry::WebViewBuilder;

/// What the main loop does for the other threads.
enum UserEvent {
    /// Script to run in the page.
    Js(String),
    /// Bring the window to the front (a new request from the native app).
    Focus,
    Quit,
}

struct Args {
    data_dir: Option<PathBuf>,
    lang: String,
    theme: String,
    mock: bool,
}

fn parse_args(args: impl Iterator<Item = String>) -> Args {
    let mut a = Args {
        data_dir: None,
        lang: "en".into(),
        theme: "dark".into(),
        mock: false,
    };
    let mut it = args;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--data-dir" => a.data_dir = it.next().map(PathBuf::from),
            "--lang" => a.lang = it.next().unwrap_or_default(),
            "--theme" => a.theme = it.next().unwrap_or_default(),
            "--mock" => a.mock = true,
            _ => {}
        }
    }
    a
}

/// State shared by the stdin reader, the IPC handler and the async tasks.
#[derive(Default)]
struct Shared {
    /// The page asked for its start data: events can go to it from now on.
    page_ready: bool,
    /// The latest report from the native app, as JSON.
    report: Option<String>,
    /// A request that arrived before the page was ready.
    pending_ask: Option<Value>,
    /// The pages' data for the AI context, by section (see protocol.rs).
    context: serde_json::Map<String, Value>,
    /// The page on screen in the native window, before the page was ready.
    view: Option<String>,
    open_settings: bool,
}

/// Runs the assistant's window until it is closed or the native app quits.
/// `args`: the command line after the program (and after `--assistant`).
pub fn run(args: impl Iterator<Item = String>) {
    let args = parse_args(args);
    vigil_core::i18n::set(if args.lang.starts_with("fr") {
        vigil_core::i18n::Lang::Fr
    } else {
        vigil_core::i18n::Lang::En
    });

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("assistant")
        .enable_all()
        .build()
        .expect("async runtime");
    let ai = Ai::load(
        args.data_dir
            .as_ref()
            .map(|d| d.join(vigil_ai::SETTINGS_FILE)),
    );
    let mock = args.mock.then(mock::Mock::default).map(Arc::new);
    let shared = Arc::new(Mutex::new(Shared::default()));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window = WindowBuilder::new()
        .with_title(vigil_core::tr!(
            "Vigil — AI assistant",
            "Vigil — Assistant IA"
        ))
        .with_inner_size(LogicalSize::new(500.0, 780.0))
        .with_min_inner_size(LogicalSize::new(380.0, 480.0))
        .with_visible(true)
        .build(&event_loop)
        .expect("window");

    let init = format!(
        "window.__VIGIL_ASSISTANT__ = {};\n{}",
        json!({ "lang": args.lang, "theme": args.theme, "protocol": protocol::VERSION, "mock": args.mock }),
        include_str!("bridge.js")
    );

    let handler = {
        let proxy = proxy.clone();
        let shared = Arc::clone(&shared);
        let ai = Arc::clone(&ai);
        let rt = rt.handle().clone();
        move |req: Request<String>| {
            let Ok(msg) = serde_json::from_str::<Value>(req.body()) else {
                return;
            };
            let id = msg["id"].as_u64().unwrap_or(0);
            let cmd = msg["cmd"].as_str().unwrap_or("").to_owned();
            let args = msg.get("args").cloned().unwrap_or(Value::Null);
            let ctx = Ctx {
                proxy: proxy.clone(),
                ai: Arc::clone(&ai),
                mock: mock.clone(),
                shared: Arc::clone(&shared),
                rt: rt.clone(),
            };
            ctx.dispatch(id, &cmd, args);
        }
    };

    let builder = WebViewBuilder::new()
        .with_initialization_script(init)
        .with_custom_protocol("vigil".into(), |_id, req| serve(req.uri().path()))
        .with_ipc_handler(handler)
        .with_url(START_URL)
        .with_devtools(cfg!(debug_assertions));
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder.with_theme(if args.theme == "light" {
            wry::Theme::Light
        } else {
            wry::Theme::Dark
        })
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window).expect("web view");
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder
            .build_gtk(window.default_vbox().expect("GTK box"))
            .expect("web view")
    };

    // Requests from the native app; its end (it quit) closes the assistant.
    {
        let proxy = proxy.clone();
        let shared = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("native-in".into())
            .spawn(move || read_native(proxy, shared))
            .expect("stdin thread");
    }
    protocol::send(&json!({ "type": "ready" }));

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Js(js)) => {
                let _ = webview.evaluate_script(&js);
            }
            Event::UserEvent(UserEvent::Focus) => {
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(UserEvent::Quit)
            | Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

#[cfg(windows)]
const START_URL: &str = "http://vigil.localhost/assistant.html";
#[cfg(not(windows))]
const START_URL: &str = "vigil://localhost/assistant.html";

/// The embedded page and its files.
fn serve(path: &str) -> Response<Cow<'static, [u8]>> {
    let name = path.trim_start_matches('/');
    let name = if name.is_empty() {
        "assistant.html"
    } else {
        name
    };
    let (status, mime, body): (u16, &str, Cow<'static, [u8]>) = match assets::get(name) {
        Some(bytes) => (200, assets::mime(name), Cow::Borrowed(bytes)),
        None if name == "assistant.html" => {
            (200, "text/html", Cow::Borrowed(assets::MISSING.as_bytes()))
        }
        None => (404, "text/plain", Cow::Borrowed(b"not found")),
    };
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .body(body)
        .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..])))
}

fn read_native(proxy: EventLoopProxy<UserEvent>, shared: Arc<Mutex<Shared>>) {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let ready = shared.lock().map(|s| s.page_ready).unwrap_or(false);
        match msg["type"].as_str() {
            Some("report") => {
                let report = msg["report"].to_string();
                if ready {
                    let _ = proxy.send_event(UserEvent::Js(format!(
                        "window.__vigil._emit('report', {report})"
                    )));
                }
                if let Ok(mut s) = shared.lock() {
                    s.report = Some(report);
                }
            }
            Some("context") => {
                let Some(section) = msg["section"].as_str().map(str::to_owned) else {
                    continue;
                };
                if ready {
                    let _ = proxy.send_event(UserEvent::Js(format!(
                        "window.__vigil._emit('context', {msg})"
                    )));
                }
                if let Ok(mut s) = shared.lock() {
                    s.context.insert(section, msg["data"].clone());
                }
            }
            Some("ask") => {
                if ready {
                    let _ = proxy
                        .send_event(UserEvent::Js(format!("window.__vigil._emit('ask', {msg})")));
                } else if let Ok(mut s) = shared.lock() {
                    s.pending_ask = Some(msg);
                }
                let _ = proxy.send_event(UserEvent::Focus);
            }
            Some("view") => {
                if let Some(view) = msg["view"].as_str() {
                    if ready {
                        let _ = proxy.send_event(UserEvent::Js(format!(
                            "window.__vigil._emit('view', {})",
                            Value::String(view.to_owned())
                        )));
                    } else if let Ok(mut s) = shared.lock() {
                        s.view = Some(view.to_owned());
                    }
                }
            }
            Some("open") => {
                if let Some(view) = msg["view"].as_str() {
                    if ready {
                        let _ = proxy.send_event(UserEvent::Js(format!(
                            "window.__vigil._emit('view', {})",
                            Value::String(view.to_owned())
                        )));
                    } else if let Ok(mut s) = shared.lock() {
                        s.view = Some(view.to_owned());
                    }
                }
                if msg["settings"].as_bool() == Some(true) {
                    if ready {
                        let _ = proxy.send_event(UserEvent::Js(
                            "window.__vigil._emit('settings', null)".into(),
                        ));
                    } else if let Ok(mut s) = shared.lock() {
                        s.open_settings = true;
                    }
                }
                let _ = proxy.send_event(UserEvent::Focus);
            }
            Some("quit") => break,
            _ => {}
        }
    }
    let _ = proxy.send_event(UserEvent::Quit);
}

/// One request from the page.
struct Ctx {
    proxy: EventLoopProxy<UserEvent>,
    ai: Arc<Ai>,
    mock: Option<Arc<mock::Mock>>,
    shared: Arc<Mutex<Shared>>,
    rt: tokio::runtime::Handle,
}

fn reply_js(id: u64, result: Result<Value, String>) -> String {
    match result {
        Ok(v) => format!("window.__vigil._resolve({id}, true, {v})"),
        Err(e) => format!("window.__vigil._resolve({id}, false, {})", Value::String(e)),
    }
}

fn channel_js(channel: u64, payload: &impl serde::Serialize) -> String {
    let v = serde_json::to_string(payload).unwrap_or_else(|_| "null".into());
    format!("window.__vigil._channel({channel}, {v})")
}

impl Ctx {
    fn reply(&self, id: u64, result: Result<Value, String>) {
        let _ = self.proxy.send_event(UserEvent::Js(reply_js(id, result)));
    }

    fn dispatch(self, id: u64, cmd: &str, args: Value) {
        let field = |name: &str| args.get(name).cloned().unwrap_or(Value::Null);
        let parse = |name: &str| -> Result<ProviderKind, String> {
            serde_json::from_value(field(name)).map_err(|e| e.to_string())
        };
        match cmd {
            "assistant_init" => {
                let mut s = self.shared.lock().unwrap_or_else(|p| p.into_inner());
                s.page_ready = true;
                let report = s
                    .report
                    .as_deref()
                    .and_then(|r| serde_json::from_str::<Value>(r).ok());
                let v = json!({ "report": report, "ask": s.pending_ask.take(), "settings": std::mem::take(&mut s.open_settings), "context": s.context.clone(), "view": s.view.take() });
                drop(s);
                self.reply(id, Ok(v));
            }
            "latest_report" => {
                let r = self.shared.lock().ok().and_then(|s| s.report.clone());
                let v = r
                    .and_then(|r| serde_json::from_str(&r).ok())
                    .unwrap_or(Value::Null);
                self.reply(id, Ok(v));
            }
            "close" => {
                self.reply(id, Ok(Value::Null));
                let _ = self.proxy.send_event(UserEvent::Quit);
            }
            "ai_get_settings" => {
                let mut view = self.ai.view();
                if let Some(m) = &self.mock {
                    view = m.view(view);
                }
                self.reply(id, serde_json::to_value(view).map_err(|e| e.to_string()));
            }
            "ai_save_settings" => {
                let r = serde_json::from_value(field("settings"))
                    .map_err(|e| e.to_string())
                    .and_then(|s| match &self.mock {
                        Some(m) => {
                            m.save(s);
                            Ok(())
                        }
                        None => self.ai.save(s),
                    });
                self.reply(id, r.map(|()| Value::Null));
            }
            "ai_set_api_key" => {
                let r = parse("provider").and_then(|p| match &self.mock {
                    Some(m) => {
                        m.set_key(p, field("key").as_str().unwrap_or(""));
                        Ok(())
                    }
                    None => vigil_ai::set_api_key(p, field("key").as_str().unwrap_or("")),
                });
                self.reply(id, r.map(|()| Value::Null));
            }
            "ai_list_models" => {
                let provider = match parse("provider") {
                    Ok(p) => p,
                    Err(e) => return self.reply(id, Err(e)),
                };
                let rt = self.rt.clone();
                rt.spawn(async move {
                    let r = match &self.mock {
                        Some(_) => Ok(mock::models(provider)),
                        None => self.ai.list_models(provider).await,
                    };
                    self.reply(id, r.map(|m| json!(m)));
                });
            }
            "ai_chat" => {
                let channel = field("channel").as_u64().unwrap_or(0);
                let request: ChatRequest = match serde_json::from_value(field("request")) {
                    Ok(r) => r,
                    Err(e) => return self.reply(id, Err(e.to_string())),
                };
                self.reply(id, Ok(Value::Null));
                let proxy = self.proxy.clone();
                let send = move |e: ChatEvent| {
                    let _ = proxy.send_event(UserEvent::Js(channel_js(channel, &e)));
                };
                let rt = self.rt.clone();
                let spawn = move |task: vigil_ai::Task| -> vigil_ai::Abort {
                    let handle = rt.spawn(task);
                    Box::new(move || handle.abort())
                };
                match &self.mock {
                    Some(m) => m.chat(request, send, spawn),
                    None => self.ai.chat(request, send, spawn),
                }
            }
            "ai_cancel" => {
                let rid = field("requestId").as_str().unwrap_or("").to_owned();
                match &self.mock {
                    Some(m) => m.cancel(&rid),
                    None => self.ai.cancel(&rid),
                }
                self.reply(id, Ok(Value::Null));
            }
            "copilot_status" => {
                let rt = self.rt.clone();
                rt.spawn(async move {
                    let status = match &self.mock {
                        Some(_) => mock::copilot_status(),
                        None => self.ai.copilot_status().await,
                    };
                    self.reply(id, serde_json::to_value(status).map_err(|e| e.to_string()));
                });
            }
            "copilot_login" => {
                let channel = field("channel").as_u64().unwrap_or(0);
                let rt = self.rt.clone();
                rt.spawn(async move {
                    let proxy = self.proxy.clone();
                    let send = move |e: LoginEvent| {
                        let _ = proxy.send_event(UserEvent::Js(channel_js(channel, &e)));
                    };
                    let r = match &self.mock {
                        Some(_) => mock::copilot_login(send).await,
                        None => self.ai.copilot_login(send).await,
                    };
                    self.reply(id, r.map(|()| Value::Null));
                });
            }
            "copilot_login_cancel" => {
                vigil_ai::copilot_login_cancel();
                self.reply(id, Ok(Value::Null));
            }
            "open_github" => {
                let url = field("url").as_str().unwrap_or("").to_owned();
                self.reply(id, vigil_ai::open_github(&url).map(|()| Value::Null));
            }
            "native" => {
                // Requests for the native window (go to a page…).
                protocol::send(&json!({ "type": "native", "request": args }));
                self.reply(id, Ok(Value::Null));
            }
            other => self.reply(id, Err(format!("unknown command: {other}"))),
        }
    }
}
