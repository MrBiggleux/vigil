//! Messages with the native app: one JSON object per line.
//!
//! Native → assistant (stdin):
//! - `{"type":"report","report":{…}}`: the latest measurements, while open;
//! - `{"type":"ask","view":"apps","appKey":"chrome","question":"…","reason":"…","insight":{"title","detail"}}`:
//!   a question from a page (every field but `type` optional); `serviceName`
//!   (`{"type":"ask","view":"services","serviceName":"wuauserv"}`) asks to
//!   present a Windows service (added in version 1 without a bump);
//! - `{"type":"open","settings":true,"view":"services"}`: show the window (on
//!   its settings), `view` being the page on screen;
//! - `{"type":"view","view":"storage"}`: the native window changed page (the
//!   panel's suggestions and context follow it);
//! - `{"type":"context","section":"services","data":…}`: a page's data for the
//!   AI context, in the JSON the Tauri commands return (sections: `services`,
//!   `software`, `storage`, `system`, `timeline`, `weekly`, `activity`,
//!   `optimizer`, `crashes` — `{"dossier": "…"}`, the crash investigation's
//!   text); sent while open, only when changed. Added in version 1 without a
//!   bump: an older assistant ignores it;
//! - `{"type":"quit"}`, or the end of stdin: close.
//!
//! Assistant → native (stdout): `{"type":"ready"}` once the window exists,
//! `{"type":"native","request":{…}}` for what the native window must do.

use std::io::Write;

/// Bumped when a message changes incompatibly.
pub const VERSION: u32 = 1;

pub fn send(msg: &serde_json::Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{msg}");
    let _ = out.flush();
}
