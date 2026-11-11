//! The page, embedded at build time (see `build.rs`).

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

/// Shown when the binary was built before `npm run build:assistant`.
pub const MISSING: &str = "<!doctype html><meta charset=utf-8><body style=\"font:14px system-ui;padding:24px\">\
<p>The assistant's page is not in this build. Run <code>npm run build:assistant</code>, then rebuild <code>vigil-assistant</code>.</p>";

pub fn get(name: &str) -> Option<&'static [u8]> {
    ASSETS.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
}

pub fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "html" => "text/html",
        "js" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}
