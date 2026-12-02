//! The banner of a remote session in progress (vigil-app `remote` watches;
//! the sessions' start and end are in Activity).

use slint::SharedString;
use vigil_app::remote::Tracked;
use vigil_app::Ctx;
use vigil_core::remote::{Live, Tool};
use vigil_core::tr;

use crate::{mock, AppWindow};

/// The sessions in progress (the preview's: `VIGIL_REMOTE=1`).
fn sessions(ctx: &Ctx) -> Vec<Tracked> {
    if mock::enabled() {
        if std::env::var_os("VIGIL_REMOTE").is_none() {
            return Vec::new();
        }
        return vec![Tracked {
            live: Live {
                tool: Tool::TeamViewer,
                key: "teamviewer".into(),
                account: None,
                from: None,
                evidence: "TeamViewer_Desktop.exe".into(),
                sure: true,
            },
            since_ms: now_ms().saturating_sub(12 * 60_000),
        }];
    }
    vigil_app::remote::live(ctx)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn hhmm(ms: u64) -> String {
    use chrono::{Local, TimeZone};
    Local
        .timestamp_millis_opt(ms as i64)
        .single()
        .map(|d| d.format("%H:%M").to_string())
        .unwrap_or_default()
}

/// Refills the banner.
pub fn refresh(ctx: &Ctx, ui: &AppWindow) {
    // Only sessions where someone is surely connected: an open Quick Assist
    // window is in Activity, not worth a banner.
    let live: Vec<Tracked> = sessions(ctx).into_iter().filter(|t| t.live.sure).collect();
    let (text, detail) = match live.as_slice() {
        [] => (String::new(), String::new()),
        [one] => {
            let since = hhmm(one.since_ms);
            let text = if one.live.tool == Tool::RemoteDesktop {
                tr!(
                    "Someone is connected with Remote Desktop",
                    "Quelqu'un est connecté par le Bureau à distance"
                )
                .to_owned()
            } else {
                tr!(
                    format!("This PC is being controlled with {}", one.live.tool.label()),
                    format!(
                        "Ce PC est contrôlé à distance avec {}",
                        one.live.tool.label()
                    )
                )
            };
            let mut detail = tr!(format!("Since {since}"), format!("Depuis {since}"));
            if let Some(a) = &one.live.account {
                detail.push_str(&tr!(format!(" · account {a}"), format!(" · compte {a}")));
            }
            if let Some(f) = &one.live.from {
                detail.push_str(&tr!(format!(" · from {f}"), format!(" · depuis {f}")));
            }
            (text, detail)
        }
        many => {
            let tools: Vec<&str> = many.iter().map(|t| t.live.tool.label()).collect();
            (
                tr!(
                    format!("{} remote sessions in progress", many.len()),
                    format!("{} sessions à distance en cours", many.len())
                ),
                tools.join(", "),
            )
        }
    };
    ui.set_remote_text(SharedString::from(text));
    ui.set_remote_detail(SharedString::from(detail));
}
