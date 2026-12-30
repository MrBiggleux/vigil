//! Scripts run in the background (vigil-core `scripts`): one Activity event
//! per script, on its own light thread, not on the sampler's tick: most of
//! them end before the next measurement.

use std::thread;
use std::time::Duration;

use crate::ctx::Ctx;
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::scripts::BackgroundScript;

use crate::activity;

/// Start of these events' subject.
pub const SUBJECT_PREFIX: &str = vigil_core::scripts::EVENT_PREFIX;

/// The same script is noted again only after this long: some run every five
/// minutes, all year round.
const REPEAT_MS: u64 = 6 * 3_600_000;

fn event(s: &BackgroundScript) -> Event {
    Event {
        id: 0,
        at_ms: activity::now_ms(),
        kind: EventKind::Problem,
        level: EventLevel::Info,
        title: s.title(),
        body: s.body(),
        subject: Some(s.subject()),
        read: false,
        topic: None,
        quiet: false,
    }
}

/// Windows only: elsewhere every program starts through shell scripts, and
/// there is no window list to tell a background one from the person's own.
pub fn start_watcher(app: &Ctx) {
    if !cfg!(windows) {
        return;
    }
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-scripts".into())
        .spawn(move || {
            let mut watcher = vigil_core::scripts::Watcher::default();
            loop {
                for script in watcher.poll() {
                    let event = event(&script);
                    let since = event.at_ms.saturating_sub(REPEAT_MS);
                    let subject = event.subject.as_deref().unwrap_or_default();
                    if !activity::seen_since(&app, subject, since) {
                        activity::record(&app, event);
                    }
                }
                thread::sleep(Duration::from_secs(1));
            }
        });
}
