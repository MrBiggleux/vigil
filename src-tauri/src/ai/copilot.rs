//! GitHub Copilot through the official Copilot CLI (`copilot`).
//!
//! Vigil never handles the GitHub credential itself: the CLI signs in with
//! GitHub's device flow (`copilot login --device-code`) and keeps its token
//! in the system credential store. Prompts go through standard input in
//! non-interactive mode (`-s --stream on`), from an empty working folder and
//! with no tool allowed, so Copilot can only answer — never edit files or run
//! commands.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum LoginEvent {
    /// The code to type on GitHub's device page.
    Code {
        code: String,
        url: String,
    },
    Line {
        text: String,
    },
    Done {
        ok: bool,
        message: String,
    },
}

/// Finds the CLI: the configured path, else `copilot` on PATH (npm installs
/// a `.cmd` shim on Windows, winget an `.exe`), else npm's global folder.
pub fn locate(configured: &str) -> Option<PathBuf> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        return p.is_file().then_some(p);
    }
    let names: &[&str] = if cfg!(windows) {
        &["copilot.exe", "copilot.cmd"]
    } else {
        &["copilot"]
    };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("WinGet")
                .join("Links"),
        );
    }
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env("COPILOT_AUTO_UPDATE", "false")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // No console window flashing up.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub async fn status(configured: &str) -> CopilotStatus {
    let Some(path) = locate(configured) else {
        return CopilotStatus {
            installed: false,
            path: None,
            version: None,
        };
    };
    let version = command(&path)
        .arg("--version")
        .output()
        .await
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.lines().next().map(|l| l.trim().to_owned()));
    CopilotStatus {
        installed: true,
        path: Some(path.display().to_string()),
        version,
    }
}

/// Model names the installed CLI accepts (from `copilot help config`).
pub async fn models(configured: &str) -> Result<Vec<String>, String> {
    let path = locate(configured).ok_or_else(not_installed)?;
    let out = command(&path)
        .args(["help", "config"])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut models = vec!["auto".to_owned()];
    models.extend(parse_models(&text));
    Ok(models)
}

fn parse_models(help: &str) -> Vec<String> {
    let mut in_model = false;
    let mut out = Vec::new();
    for line in help.lines() {
        let t = line.trim();
        if t.starts_with("`model`:") {
            in_model = true;
            continue;
        }
        if in_model {
            match t.strip_prefix("- \"").and_then(|r| r.strip_suffix('"')) {
                Some(name) => out.push(name.to_owned()),
                None => break,
            }
        }
    }
    out
}

/// Runs `copilot login --device-code`, reporting the code to show the user.
pub async fn login(configured: &str, on_event: impl Fn(LoginEvent)) -> Result<(), String> {
    let path = locate(configured).ok_or_else(not_installed)?;
    let mut child = command(&path)
        .args(["login", "--device-code"])
        .spawn()
        .map_err(|e| format!("Could not start Copilot CLI: {e}"))?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;
    let mut lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    let mut sent_code = false;
    let mut transcript = String::new();

    loop {
        let line = tokio::select! {
            l = lines.next_line() => l,
            l = err_lines.next_line() => l,
        };
        match line {
            Ok(Some(raw)) => {
                let text = strip_ansi(&raw);
                transcript.push_str(&text);
                transcript.push('\n');
                if !sent_code {
                    if let Some(code) = find_device_code(&transcript) {
                        sent_code = true;
                        let url = find_url(&transcript)
                            .unwrap_or_else(|| "https://github.com/login/device".into());
                        on_event(LoginEvent::Code { code, url });
                    }
                }
                if !text.trim().is_empty() {
                    on_event(LoginEvent::Line { text });
                }
            }
            Ok(None) => break,
            Err(_) => break,
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let message = transcript
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_owned();
    on_event(LoginEvent::Done {
        ok: status.success(),
        message,
    });
    Ok(())
}

/// Streams an answer. `prompt` is the whole conversation as plain text.
pub async fn chat(
    configured: &str,
    token: Option<&str>,
    model: &str,
    prompt: &str,
    mut on_text: impl FnMut(String),
) -> Result<(), String> {
    let path = locate(configured).ok_or_else(not_installed)?;
    // An empty folder: Copilot must not read the user's files.
    let workdir = std::env::temp_dir().join("vigil-copilot");
    std::fs::create_dir_all(&workdir).map_err(|e| e.to_string())?;

    let mut cmd = command(&path);
    if let Some(token) = token.filter(|t| !t.is_empty()) {
        // Optional fine-grained PAT ("Copilot Requests" permission).
        cmd.env("COPILOT_GITHUB_TOKEN", token);
    }
    cmd.current_dir(&workdir).args([
        "-s",
        "--stream",
        "on",
        "--log-level",
        "none",
        "--disable-builtin-mcps",
        "--disallow-temp-dir",
    ]);
    if !model.is_empty() && model != "auto" {
        cmd.args(["--model", model]);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start Copilot CLI: {e}"))?;

    // The prompt goes through stdin: no command-line length or quoting limits.
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    stdin
        .write_all(prompt.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    drop(stdin);

    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let mut stderr = child.stderr.take().ok_or("no stderr")?;
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s).await;
        s
    });

    let mut produced = String::new();
    let mut buf = vec![0u8; 4096];
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let n = stdout.read(&mut buf).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        pending.extend_from_slice(&buf[..n]);
        // Only forward complete UTF-8 sequences.
        let valid = match std::str::from_utf8(&pending) {
            Ok(_) => pending.len(),
            Err(e) => e.valid_up_to(),
        };
        if valid > 0 {
            let text = strip_ansi(&String::from_utf8_lossy(&pending[..valid]));
            pending.drain(..valid);
            produced.push_str(&text);
            on_text(text);
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let errors = err_task.await.unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        let detail = if errors.trim().is_empty() {
            produced
        } else {
            errors
        };
        Err(explain(&strip_ansi(&detail)))
    }
}

fn explain(output: &str) -> String {
    let first = output
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("Copilot CLI failed.");
    let first = first.trim_start_matches("Error:").trim();
    let lower = output.to_lowercase();
    if lower.contains("authenticat") || lower.contains("login") || lower.contains("not logged in") {
        format!("{first} — Sign in with GitHub in AI settings (Copilot).")
    } else if lower.contains("not available") && lower.contains("model") {
        format!("{first} — Pick another model in AI settings.")
    } else {
        first.to_owned()
    }
}

fn not_installed() -> String {
    "GitHub Copilot CLI is not installed. Install it with “winget install GitHub.Copilot” or “npm install -g @github/copilot”.".into()
}

/// Removes terminal colour codes.
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// GitHub device codes look like "ABCD-1234".
fn find_device_code(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find_map(|w| {
            let b = w.as_bytes();
            let ok = b.len() == 9
                && b[4] == b'-'
                && b.iter()
                    .enumerate()
                    .all(|(i, c)| i == 4 || c.is_ascii_uppercase() || c.is_ascii_digit());
            ok.then(|| w.to_owned())
        })
}

fn find_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|w| w.trim_matches(|c: char| c == '.' || c == ',' || c == ')' || c == '(' || c == '"'))
        .find(|w| w.starts_with("https://") && w.contains("github"))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_model_list() {
        let help = "  `model`: AI model to use.\n    - \"claude-sonnet-5.5\"\n    - \"gpt-6.1-sol\"\n\n  `contextTier`: x\n    - \"nope\"\n";
        assert_eq!(parse_models(help), vec!["claude-sonnet-5.5", "gpt-6.1-sol"]);
    }

    #[test]
    fn finds_device_code_and_url() {
        let out = "\u{1b}[1mTo authenticate, visit https://github.com/login/device and enter code \u{1b}[32mAB12-CD34\u{1b}[0m.";
        let clean = strip_ansi(out);
        assert_eq!(find_device_code(&clean).as_deref(), Some("AB12-CD34"));
        assert_eq!(
            find_url(&clean).as_deref(),
            Some("https://github.com/login/device")
        );
        assert_eq!(find_device_code("use --device-code flag"), None);
    }

    #[test]
    fn explains_auth_errors() {
        let msg = explain("Error: No authentication information found.\nRun copilot login");
        assert!(msg.contains("Sign in with GitHub"));
    }
}

#[cfg(test)]
mod live {
    /// Runs against a real Copilot CLI: `VIGIL_COPILOT_PATH=… cargo test -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn talks_to_the_installed_cli() {
        let path = std::env::var("VIGIL_COPILOT_PATH").unwrap_or_default();
        let status = super::status(&path).await;
        println!("status: {status:?}");
        assert!(status.installed);
        let models = super::models(&path).await.unwrap();
        println!("models: {}", models.len());
        assert!(models.len() > 1);
        let mut text = String::new();
        let result = super::chat(&path, None, "auto", "Reply with the word ready.", |t| {
            text.push_str(&t)
        })
        .await;
        println!("result: {result:?} text: {text:?}");
    }
}
