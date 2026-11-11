//! Messages with the native app: one JSON object per line.
//!
//! Native → assistant (stdin):
//! - `{"type":"report","report":{…}}`: the latest measurements, while open;
//! - `{"type":"ask","view":"apps","appKey":"chrome","question":"…","reason":"…","insight":{"title","detail"}}`:
//!   a question from a page (every field but `type` optional);
//! - `{"type":"open","settings":true}`: show the window (on its settings);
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
