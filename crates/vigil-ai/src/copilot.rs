//! GitHub Copilot through the official Copilot CLI (`copilot`).
//!
//! Vigil never handles the GitHub credential itself: the CLI signs in with
//! GitHub's device flow (`copilot login --device-code`) and keeps its token
//! in the system credential store. Whether it is signed in is read from the
//! CLI's own files (`~/.copilot/config.json`, GitHub CLI's `hosts.yml`) or
//! token variables, so the sign-in survives restarts of Vigil. Same rules as
//! the Bestiaire kit used by Gitsune. Prompts go through standard input in
//! non-interactive mode (`-s --stream on`), from an empty working folder and
//! with no tool allowed, so Copilot can only answer — never edit files or run
//! commands.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    /// The account the CLI will use; `None` means a sign-in is needed.
    pub auth: Option<CopilotAuth>,
}

/// Where the CLI gets its identity, in the order it looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuthSource {
    /// A token variable (`COPILOT_GITHUB_TOKEN`, `GH_TOKEN`, `GITHUB_TOKEN`).
    Env,
    /// An account signed in with `copilot login`.
    Login,
    /// GitHub CLI's session (`gh auth login`).
    Gh,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotAuth {
    pub source: AuthSource,
    /// GitHub user name, when known.
    pub login: Option<String>,
    /// Host (`https://github.com`, GHE…) or the variable's name.
    pub detail: Option<String>,
}

/// The device code stays valid for 15 minutes.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(900);
/// Time left to the CLI to save its token once the sign-in is seen.
const LOGIN_GRACE: Duration = Duration::from_secs(8);
const TOKEN_VARS: [&str; 3] = ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"];

static LOGIN_CANCEL: AtomicBool = AtomicBool::new(false);

/// Stops the sign-in in progress, if any.
pub fn cancel_login() {
    LOGIN_CANCEL.store(true, Ordering::SeqCst);
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// The CLI's settings file (`COPILOT_HOME`, else `~/.copilot`).
fn copilot_config() -> Option<PathBuf> {
    let dir = std::env::var_os("COPILOT_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".copilot")))?;
    Some(dir.join("config.json"))
}

/// GitHub CLI's `hosts.yml`.
fn gh_hosts() -> Option<PathBuf> {
    let env = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let dir = env("GH_CONFIG_DIR").or_else(|| {
        if cfg!(windows) {
            env("APPDATA").map(|d| d.join("GitHub CLI"))
        } else {
            env("XDG_CONFIG_HOME")
                .map(|d| d.join("gh"))
                .or_else(|| home().map(|h| h.join(".config").join("gh")))
        }
    })?;
    Some(dir.join("hosts.yml"))
}

/// The account `copilot login` remembered. Only names are read, never tokens.
/// CLI 1.x writes camelCase keys, older versions snake_case: both are read.
fn login_from_config(text: &str) -> Option<CopilotAuth> {
    // The file may start with `//` comment lines.
    let json: String = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let value: serde_json::Value = serde_json::from_str(&json).ok()?;
    let user = |v: &serde_json::Value| {
        let login = v["login"].as_str().filter(|s| !s.trim().is_empty())?;
        Some((login.to_owned(), v["host"].as_str().map(str::to_owned)))
    };
    let key = |camel: &str, snake: &str| {
        let v = &value[camel];
        if v.is_null() {
            value[snake].clone()
        } else {
            v.clone()
        }
    };
    let users: Option<Vec<(String, Option<String>)>> = key("loggedInUsers", "logged_in_users")
        .as_array()
        .map(|list| list.iter().filter_map(user).collect());
    let last = user(&key("lastLoggedInUser", "last_logged_in_user"));
    let chosen = match (&users, last) {
        (Some(users), Some(last)) if users.iter().any(|u| u.0 == last.0) => Some(last),
        (Some(users), _) => users.first().cloned(),
        (None, last) => last,
    };
    if let Some((login, host)) = chosen {
        return Some(CopilotAuth {
            source: AuthSource::Login,
            login: Some(login),
            detail: host,
        });
    }
    let has_tokens = match &key("copilotTokens", "copilot_tokens") {
        serde_json::Value::String(s) => !s.trim().is_empty(),
        serde_json::Value::Object(o) => !o.is_empty(),
        _ => false,
    };
    has_tokens.then_some(CopilotAuth {
        source: AuthSource::Login,
        login: None,
        detail: None,
    })
}

/// GitHub CLI's github.com account (only the `user:` line is read).
fn login_from_gh_hosts(text: &str) -> Option<CopilotAuth> {
    let mut in_github = false;
    for line in text.lines() {
        if !line.starts_with(' ') && !line.starts_with('\t') {
            in_github = line.trim_end() == "github.com:";
            continue;
        }
        let Some(user) = line.trim().strip_prefix("user:").filter(|_| in_github) else {
            continue;
        };
        let user = user.trim().trim_matches(['"', '\'']);
        if !user.is_empty() {
            return Some(CopilotAuth {
                source: AuthSource::Gh,
                login: Some(user.to_owned()),
                detail: Some("github.com".into()),
            });
        }
    }
    None
}

fn config_auth() -> Option<CopilotAuth> {
    login_from_config(&std::fs::read_to_string(copilot_config()?).ok()?)
}

/// The identity the CLI will use, in its own search order. Local files only:
/// no network, no billed request (it can't tell whether a token expired).
pub fn auth(token_saved_in_vigil: bool) -> Option<CopilotAuth> {
    if token_saved_in_vigil {
        return Some(CopilotAuth {
            source: AuthSource::Env,
            login: None,
            // A marker read by the UI (not shown as is): stays in English.
            detail: Some("token saved in Vigil".into()),
        });
    }
    if let Some(var) = TOKEN_VARS
        .iter()
        .find(|v| std::env::var_os(v).is_some_and(|x| !x.is_empty()))
    {
        return Some(CopilotAuth {
            source: AuthSource::Env,
            login: None,
            detail: Some((*var).to_owned()),
        });
    }
    config_auth().or_else(|| login_from_gh_hosts(&std::fs::read_to_string(gh_hosts()?).ok()?))
}

/// Folders searched besides PATH: an app started from a shortcut or the
/// Finder doesn't inherit the terminal's PATH (npm, Homebrew…).
fn extra_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(appdata).join("npm"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let local = PathBuf::from(local);
            dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
            dirs.push(local.join("Programs").join("GitHub Copilot CLI"));
        }
    } else {
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
        if let Some(home) = home() {
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".npm-global/bin"));
            dirs.push(home.join(".volta/bin"));
        }
    }
    dirs
}

/// PATH plus the usual install folders (the npm CLI needs `node` next to it).
fn search_path() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    for dir in extra_dirs() {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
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
    search_path()
        .iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    if let Ok(path) = std::env::join_paths(search_path()) {
        cmd.env("PATH", path);
    }
    cmd.env("COPILOT_AUTO_UPDATE", "false")
        .env("NO_COLOR", "1")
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

pub async fn status(configured: &str, token_saved: bool) -> CopilotStatus {
    let Some(path) = locate(configured) else {
        return CopilotStatus {
            installed: false,
            path: None,
            version: None,
            auth: None,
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
        auth: auth(token_saved),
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
/// Falls back to plain `copilot login` on CLIs older than `--device-code`.
pub async fn login(configured: &str, on_event: impl Fn(LoginEvent)) -> Result<(), String> {
    let path = locate(configured).ok_or_else(not_installed)?;
    LOGIN_CANCEL.store(false, Ordering::SeqCst);
    let (ok, transcript) = login_with(&path, &["login", "--device-code"], &on_event).await?;
    let (ok, transcript) = if !ok && unknown_option(&transcript) {
        login_with(&path, &["login"], &on_event).await?
    } else {
        (ok, transcript)
    };
    let message = if ok {
        match config_auth().and_then(|a| a.login) {
            Some(user) => vigil_core::tr!(
                format!("Signed in as {user}"),
                format!("Connecté en tant que {user}")
            ),
            None => vigil_core::tr!("Signed in.", "Connecté.").to_owned(),
        }
    } else {
        transcript
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or(vigil_core::tr!(
                "Sign-in did not complete.",
                "La connexion n'a pas abouti."
            ))
            .trim()
            .to_owned()
    };
    on_event(LoginEvent::Done { ok, message });
    Ok(())
}

fn unknown_option(output: &str) -> bool {
    let lower = output.to_lowercase();
    lower.contains("unknown option") || lower.contains("unknown argument")
}

/// One login attempt: `(succeeded, transcript)`.
async fn login_with(
    path: &Path,
    args: &[&str],
    on_event: &impl Fn(LoginEvent),
) -> Result<(bool, String), String> {
    let mut child = command(path)
        .args(args)
        // Nothing to type: an open stdin could keep the CLI waiting.
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| could_not_start(&e))?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;
    let mut lines = BufReader::new(stdout).lines();
    let mut err_lines = BufReader::new(stderr).lines();
    let (mut out_open, mut err_open) = (true, true);
    let mut sent_code = false;
    let mut transcript = String::new();
    let started = Instant::now();
    // A new account in the CLI's config means the sign-in went through, even
    // if the CLI takes its time to exit.
    let before = config_auth();
    let mut signed_in: Option<Instant> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(1000));

    loop {
        tokio::select! {
            l = lines.next_line(), if out_open => match l {
                Ok(Some(raw)) => handle_line(&raw, &mut transcript, &mut sent_code, on_event),
                _ => out_open = false,
            },
            l = err_lines.next_line(), if err_open => match l {
                Ok(Some(raw)) => handle_line(&raw, &mut transcript, &mut sent_code, on_event),
                _ => err_open = false,
            },
            status = child.wait() => {
                let ok = status.map(|s| s.success()).unwrap_or(false);
                // Drain what is left (the error message, usually).
                while let Ok(Some(raw)) = lines.next_line().await {
                    handle_line(&raw, &mut transcript, &mut sent_code, on_event);
                }
                while let Ok(Some(raw)) = err_lines.next_line().await {
                    handle_line(&raw, &mut transcript, &mut sent_code, on_event);
                }
                return Ok((ok || signed_in.is_some(), transcript));
            }
            _ = tick.tick() => {
                if signed_in.is_none()
                    && (transcript.contains("Signed in successfully")
                        || config_auth().is_some_and(|now| Some(now) != before))
                {
                    signed_in = Some(Instant::now());
                }
                if LOGIN_CANCEL.swap(false, Ordering::SeqCst) {
                    let _ = child.kill().await;
                    // Compared verbatim by the UI: stays in English.
                    return Ok((false, "Sign-in cancelled.".into()));
                }
                // Signed in but the CLI lingers: stop it once the token is saved.
                if signed_in.is_some_and(|at| at.elapsed() > LOGIN_GRACE) {
                    let _ = child.kill().await;
                    return Ok((true, transcript));
                }
                if started.elapsed() > LOGIN_TIMEOUT {
                    let _ = child.kill().await;
                    return Ok((
                        false,
                        vigil_core::tr!(
                            "The sign-in code expired. Try again.",
                            "Le code de connexion a expiré. Réessayez."
                        )
                        .into(),
                    ));
                }
            }
        }
    }
}

fn handle_line(
    raw: &str,
    transcript: &mut String,
    sent_code: &mut bool,
    on_event: &impl Fn(LoginEvent),
) {
    let text = strip_ansi(raw);
    transcript.push_str(&text);
    transcript.push('\n');
    if !*sent_code {
        if let Some(code) = find_device_code(transcript) {
            *sent_code = true;
            let url =
                find_url(transcript).unwrap_or_else(|| "https://github.com/login/device".into());
            on_event(LoginEvent::Code { code, url });
        }
    }
    if !text.trim().is_empty() {
        on_event(LoginEvent::Line { text });
    }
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
    let mut child = cmd.spawn().map_err(|e| could_not_start(&e))?;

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
        .unwrap_or(vigil_core::tr!(
            "Copilot CLI failed.",
            "La CLI Copilot a échoué."
        ));
    let first = first.trim_start_matches("Error:").trim();
    let lower = output.to_lowercase();
    if lower.contains("authenticat") || lower.contains("login") || lower.contains("not logged in") {
        vigil_core::tr!(
            format!("{first} — Sign in with GitHub in AI settings (Copilot)."),
            format!("{first} — Connectez-vous avec GitHub dans les réglages de l'assistant IA (Copilot).")
        )
    } else if lower.contains("not available") && lower.contains("model") {
        vigil_core::tr!(
            format!("{first} — Pick another model in AI settings."),
            format!("{first} — Choisissez un autre modèle dans les réglages de l'assistant IA.")
        )
    } else {
        first.to_owned()
    }
}

fn could_not_start(e: &std::io::Error) -> String {
    vigil_core::tr!(
        format!("Could not start Copilot CLI: {e}"),
        format!("Impossible de lancer la CLI Copilot\u{202f}: {e}")
    )
}

fn not_installed() -> String {
    vigil_core::tr!(
        "GitHub Copilot CLI is not installed. Install it with “winget install GitHub.Copilot” or “npm install -g @github/copilot”.",
        "La CLI GitHub Copilot n'est pas installée. Installez-la avec «\u{a0}winget install GitHub.Copilot\u{a0}» ou «\u{a0}npm install -g @github/copilot\u{a0}»."
    )
    .into()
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
    fn reads_signed_in_account() {
        let config = "// Copilot CLI\n{ \"lastLoggedInUser\": { \"host\": \"https://github.com\", \"login\": \"alex\" },\n  \"loggedInUsers\": [{ \"host\": \"https://github.com\", \"login\": \"alex\" }] }";
        let auth = login_from_config(config).unwrap();
        assert_eq!(auth.login.as_deref(), Some("alex"));
        assert_eq!(auth.source, AuthSource::Login);
        let old = r#"{ "last_logged_in_user": { "login": "sam" } }"#;
        assert_eq!(
            login_from_config(old).unwrap().login.as_deref(),
            Some("sam")
        );
        let tokens = login_from_config(r#"{ "copilot_tokens": { "https://github.com:x": "…" } }"#);
        assert!(tokens.is_some_and(|a| a.login.is_none()));
        assert_eq!(login_from_config(r#"{ "loggedInUsers": [] }"#), None);
        assert_eq!(login_from_config("not json"), None);
    }

    #[test]
    fn reads_github_cli_account() {
        let hosts =
            "github.com:\n    oauth_token: secret\n    user: alex\n    git_protocol: https\n";
        assert_eq!(
            login_from_gh_hosts(hosts).unwrap().login.as_deref(),
            Some("alex")
        );
        assert_eq!(
            login_from_gh_hosts("ghe.example.com:\n    user: bob\n"),
            None
        );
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
        let status = super::status(&path, false).await;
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
