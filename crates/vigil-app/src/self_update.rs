//! Vigil updates itself from its public GitHub releases.
//!
//! In the background: look for a newer version, download the file for this
//! system and check it against the release's `SHA256SUMS.txt`. Installing
//! waits for one click (Vigil closes and comes back). Where Vigil can't
//! replace itself (portable copy, .deb, .rpm, macOS), it says so and opens
//! the release's page.
//!
//! What the checksum guarantees: the file is the one published on GitHub,
//! whole. It is not a signature: trust rests on HTTPS and on the GitHub
//! account that publishes. Requests carry nothing but Vigil's version.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use vigil_core::journal::{Event, EventKind, EventLevel};
use vigil_core::tr;

use crate::ctx::Ctx;
use crate::{activity, rt};

const API: &str = "https://api.github.com/repos/MrBiggleux/vigil/releases?per_page=20";
/// Files are only ever taken from here.
const DOWNLOADS: &str = "https://github.com/MrBiggleux/vigil/releases/download/";
const RELEASES_PAGE: &str = "https://github.com/MrBiggleux/vigil/releases";
const SUMS: &str = "SHA256SUMS.txt";
const FILE: &str = "self-update.json";
/// An installer is about 20 MB, an AppImage about 100.
const MAX_BYTES: u64 = 400 * 1024 * 1024;
const FIRST_DELAY: Duration = Duration::from_secs(45);
const EVERY: Duration = Duration::from_secs(6 * 3600);

/// Passed to the new version: the old one may still be closing.
pub const UPDATED_ARG: &str = "--updated";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

// ---------------------------------------------------------------- state

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Look for new versions and download them.
    pub automatic: bool,
    /// Also the versions still being tested.
    pub beta: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            automatic: true,
            // Someone who runs a beta wants the next one.
            beta: Version::parse(current_version()).is_ok_and(|v| !v.pre.is_empty()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// Newer, but this copy can't replace itself: see the release's page.
    Manual,
    /// Percent.
    Downloading(u8),
    Ready,
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub struct View {
    pub phase: Phase,
    /// The newer version, once one is known.
    pub version: Option<String>,
}

#[derive(Default)]
struct Inner {
    view: View,
    settings: Settings,
    /// The checked file and its SHA-256, checked again before it runs.
    file: Option<(PathBuf, String)>,
    page: Option<String>,
}

#[derive(Default)]
pub struct UpdateState(Mutex<Inner>);

impl UpdateState {
    pub fn load(app: &Ctx) -> Self {
        let settings = settings_file(app)
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self(Mutex::new(Inner {
            settings,
            ..Inner::default()
        }))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn settings_file(app: &Ctx) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join(FILE))
}

pub fn view(app: &Ctx) -> View {
    app.state::<UpdateState>().lock().view.clone()
}

pub fn settings(app: &Ctx) -> Settings {
    app.state::<UpdateState>().lock().settings
}

pub fn set_settings(app: &Ctx, settings: Settings) {
    let changed = {
        let mut inner = app.state::<UpdateState>().lock();
        std::mem::replace(&mut inner.settings, settings) != settings
    };
    if !changed {
        return;
    }
    if let Some(f) = settings_file(app) {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, serde_json::to_string(&settings).unwrap_or_default());
    }
    if settings.automatic {
        check(app);
    }
}

fn set_phase(app: &Ctx, phase: Phase) {
    {
        let mut inner = app.state::<UpdateState>().lock();
        if inner.view.phase == phase {
            return;
        }
        inner.view.phase = phase;
    }
    let _ = app.emit("self-update", ());
}

// ---------------------------------------------------------------- this copy

/// How this copy of Vigil was installed, hence how it is replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// By Vigil-Setup: run the new one silently.
    Windows,
    /// The AppImage's file, replaced in place.
    AppImage(PathBuf),
    /// Portable copy, system package, macOS: by hand.
    Manual,
}

pub fn install() -> Install {
    #[cfg(windows)]
    {
        let registered = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Vigil")
            .and_then(|k| k.get_value::<String, _>("InstallDir"));
        let here = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf));
        if let (Ok(dir), Some(here)) = (registered, here) {
            let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            };
            if same(Path::new(&dir), &here) {
                return Install::Windows;
            }
        }
    }
    #[cfg(target_os = "linux")]
    if let Some(file) = std::env::var_os("APPIMAGE").map(PathBuf::from) {
        if file.is_file() {
            return Install::AppImage(file);
        }
    }
    Install::Manual
}

/// The file of a release for this copy (names set by the release workflow).
fn asset_name(install: &Install, version: &Version) -> Option<String> {
    match install {
        Install::Windows => Some(format!("Vigil-Setup-{version}.exe")),
        Install::AppImage(_) => {
            let arch = match std::env::consts::ARCH {
                "x86_64" => "amd64",
                other => other,
            };
            Some(format!("Vigil_{version}_{arch}.AppImage"))
        }
        Install::Manual => None,
    }
}

// ---------------------------------------------------------------- releases

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// The newest release above the current version, beta versions if asked.
fn newest<'a>(
    releases: &'a [Release],
    current: &Version,
    beta: bool,
) -> Option<(Version, &'a Release)> {
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            let v = Version::parse(r.tag_name.strip_prefix('v')?).ok()?;
            Some((v, r))
        })
        .filter(|(v, r)| beta || (!r.prerelease && v.pre.is_empty()))
        .filter(|(v, _)| v > current)
        .max_by(|a, b| a.0.cmp(&b.0))
}

/// The SHA-256 of a file in `SHA256SUMS.txt` ("<hex>  <name>" per line).
fn checksum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim_start().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hasher)?;
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("Vigil/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

async fn get(client: &reqwest::Client, url: &str) -> Result<reqwest::Response, String> {
    client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        // Without the address: it means nothing to the reader.
        .map_err(|e| e.without_url().to_string())
}

/// Downloads `url` to `target`, only kept if its SHA-256 is the expected one.
async fn download(
    client: &reqwest::Client,
    url: &str,
    size: u64,
    expected: &str,
    target: &Path,
    progress: impl Fn(u8),
) -> Result<(), String> {
    use std::io::Write;
    let part = target.with_extension("part");
    let result = async {
        let mut response = get(client, url).await?;
        let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
        let mut done = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| e.without_url().to_string())?
        {
            done += chunk.len() as u64;
            if done > MAX_BYTES {
                return Err(tr!("The file is too large.", "Le fichier est trop gros.").to_owned());
            }
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(|e| e.to_string())?;
            if let Some(percent) = (done * 100).checked_div(size) {
                progress(percent.min(100) as u8);
            }
        }
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        if hex(&hasher.finalize()) != expected {
            return Err(tr!(
                "The downloaded file doesn't match the published one: it was deleted.",
                "Le fichier téléchargé ne correspond pas à celui qui est publié\u{a0}: il a été supprimé."
            )
            .to_owned());
        }
        std::fs::rename(&part, target).map_err(|e| e.to_string())
    }
    .await;
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

// ---------------------------------------------------------------- the check

/// Starts a check in the background; does nothing while one runs.
pub fn check(app: &Ctx) {
    {
        let mut inner = app.state::<UpdateState>().lock();
        if matches!(inner.view.phase, Phase::Checking | Phase::Downloading(_)) {
            return;
        }
        inner.view.phase = Phase::Checking;
    }
    let _ = app.emit("self-update", ());
    let app = app.clone();
    rt::runtime().spawn(async move {
        let phase = match run(&app).await {
            Ok(phase) => phase,
            Err(e) => Phase::Failed(e),
        };
        set_phase(&app, phase);
    });
}

async fn run(app: &Ctx) -> Result<Phase, String> {
    let settings = settings(app);
    let current = Version::parse(current_version()).map_err(|e| e.to_string())?;
    let client = client()?;
    let releases: Vec<Release> = get(&client, API)
        .await?
        .json()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let Some((version, release)) = newest(&releases, &current, settings.beta) else {
        let mut inner = app.state::<UpdateState>().lock();
        inner.view.version = None;
        inner.file = None;
        return Ok(Phase::UpToDate);
    };
    {
        let mut inner = app.state::<UpdateState>().lock();
        inner.view.version = Some(version.to_string());
        inner.page = Some(format!("{RELEASES_PAGE}/tag/{}", release.tag_name));
        inner.file = None;
    }

    let find = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name && a.browser_download_url.starts_with(DOWNLOADS))
    };
    let asset = asset_name(&install(), &version).and_then(|n| find(&n));
    let (Some(asset), Some(sums)) = (asset, find(SUMS)) else {
        announce(app, &version, false);
        return Ok(Phase::Manual);
    };
    let sums = get(&client, &sums.browser_download_url)
        .await?
        .text()
        .await
        .map_err(|e| e.without_url().to_string())?;
    let expected = checksum(&sums, &asset.name).ok_or_else(|| {
        tr!(
            "This version has no checksum: it can't be verified.",
            "Cette version n'a pas de somme de contrôle\u{a0}: impossible de la vérifier."
        )
        .to_owned()
    })?;

    let dir = app.path().app_cache_dir()?.join("self-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(&asset.name);
    // Files of earlier versions.
    for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if old.path() != target {
            let _ = std::fs::remove_file(old.path());
        }
    }
    if sha256_of(&target).ok().as_ref() != Some(&expected) {
        set_phase(app, Phase::Downloading(0));
        download(
            &client,
            &asset.browser_download_url,
            asset.size,
            &expected,
            &target,
            |percent| set_phase(app, Phase::Downloading(percent)),
        )
        .await?;
    }
    app.state::<UpdateState>().lock().file = Some((target, expected));
    announce(app, &version, true);
    Ok(Phase::Ready)
}

/// One line in Activity per version (with a notification, like any update).
fn announce(app: &Ctx, version: &Version, ready: bool) {
    let subject = format!("updates:vigil:{version}");
    if activity::seen_since(app, &subject, 0) {
        return;
    }
    activity::record(
        app,
        Event {
            id: 0,
            at_ms: activity::now_ms(),
            kind: EventKind::Updates,
            level: EventLevel::Info,
            title: tr!(
                format!("Vigil {version} is available"),
                format!("Vigil {version} est disponible")
            ),
            body: if ready {
                tr!(
                    "It is downloaded and verified. Install it in one click from Settings → Updates.",
                    "La version est téléchargée et vérifiée. Installez-la en un clic dans Réglages → Mises à jour."
                )
            } else {
                tr!(
                    "This copy of Vigil is updated by hand: Settings → Updates opens the download page.",
                    "Cette copie de Vigil se met à jour à la main\u{a0}: Réglages → Mises à jour ouvre la page de téléchargement."
                )
            }
            .to_owned(),
            subject: Some(subject),
            read: false,
            topic: None,
            quiet: false,
        },
    );
}

pub fn start_watcher(app: &Ctx) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-self-update".into())
        .spawn(move || {
            thread::sleep(FIRST_DELAY);
            loop {
                let ready = view(&app).phase == Phase::Ready;
                if settings(&app).automatic && !ready {
                    check(&app);
                }
                thread::sleep(EVERY);
            }
        });
}

// ---------------------------------------------------------------- install

/// Opens the new version's page (what changed, and the files).
pub fn open_page(app: &Ctx) -> Result<(), String> {
    let page = app.state::<UpdateState>().lock().page.clone();
    open::that(page.as_deref().unwrap_or(RELEASES_PAGE)).map_err(|e| e.to_string())
}

/// Installs the downloaded version. On success the caller must quit at once:
/// the new version starts by itself.
pub fn apply(app: &Ctx) -> Result<(), String> {
    let result = start_install(app);
    if let Err(e) = &result {
        app.state::<UpdateState>().lock().file = None;
        set_phase(app, Phase::Failed(e.clone()));
    }
    result
}

fn start_install(app: &Ctx) -> Result<(), String> {
    let file = app.state::<UpdateState>().lock().file.clone();
    let (file, expected) = file.ok_or("nothing to install")?;
    // The file waited in a folder other programs can write to.
    if sha256_of(&file).map_err(|e| e.to_string())? != expected {
        let _ = std::fs::remove_file(&file);
        return Err(tr!(
            "The downloaded file has changed since: check for updates again.",
            "Le fichier téléchargé a changé depuis\u{a0}: relancez la recherche."
        )
        .to_owned());
    }
    match install() {
        // Waits for Vigil to close, installs, starts it again (vigil.nsi).
        Install::Windows => std::process::Command::new(&file)
            .args(["/S", "/UPDATE"])
            .spawn()
            .map(drop)
            .map_err(|e| e.to_string()),
        Install::AppImage(current) => {
            replace_file(&file, &current).map_err(|e| {
                let e = e.to_string();
                tr!(
                    format!("Vigil's file can't be replaced: {e}"),
                    format!("Impossible de remplacer le fichier de Vigil\u{a0}: {e}")
                )
            })?;
            let mut command = std::process::Command::new(&current);
            // The old AppImage's own variables point into its mounted files.
            for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD", "LD_LIBRARY_PATH"] {
                command.env_remove(name);
            }
            command
                .arg(UPDATED_ARG)
                .spawn()
                .map(drop)
                .map_err(|e| e.to_string())
        }
        Install::Manual => open_page(app),
    }
}

/// Puts `new` in place of `current` in one move: never a half-written file,
/// and the running program keeps the old one until it ends.
fn replace_file(new: &Path, current: &Path) -> std::io::Result<()> {
    let mut name = current.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    let staged = current.with_file_name(name);
    let result = std::fs::copy(new, &staged)
        .and_then(|_| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
            }
            Ok(())
        })
        .and_then(|()| std::fs::rename(&staged, current));
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease,
            assets: Vec::new(),
        }
    }

    fn pick(current: &str, beta: bool) -> Option<String> {
        let list = [
            release("v0.4.0-beta.2", true),
            release("v0.4.0-beta.10", true),
            release("v0.3.0", false),
            release("v0.3.1", false),
            release("kit-v9.0.0", false),
        ];
        newest(&list, &Version::parse(current).unwrap(), beta).map(|(v, _)| v.to_string())
    }

    #[test]
    fn picks_the_newest_version_of_the_channel() {
        assert_eq!(pick("0.3.0", false).as_deref(), Some("0.3.1"));
        assert_eq!(pick("0.3.0", true).as_deref(), Some("0.4.0-beta.10"));
        assert_eq!(pick("0.4.0-beta.2", true).as_deref(), Some("0.4.0-beta.10"));
        // Never back to an older version, nor from the final one to its beta.
        assert_eq!(pick("0.4.0-beta.2", false), None);
        assert_eq!(pick("0.4.0", true), None);
        // A draft is not published.
        let mut draft = release("v9.0.0", false);
        draft.draft = true;
        assert!(newest(&[draft], &Version::new(0, 1, 0), true).is_none());
    }

    #[test]
    fn reads_checksums() {
        let a = "a".repeat(64);
        let sums = format!(
            "{a}  Vigil-Setup-1.0.0.exe\nnothex  other.exe\n{} *bin.exe\n",
            "B".repeat(64)
        );
        assert_eq!(checksum(&sums, "Vigil-Setup-1.0.0.exe"), Some(a));
        assert_eq!(checksum(&sums, "bin.exe"), Some("b".repeat(64)));
        assert_eq!(checksum(&sums, "other.exe"), None);
        assert_eq!(checksum(&sums, "Setup-1.0.0.exe"), None);
    }

    /// Serves `body` once per connection, on this machine only.
    fn serve(body: &'static [u8]) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let _ = s.read(&mut [0; 2048]);
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(body);
            }
        });
        url
    }

    #[test]
    fn keeps_only_the_published_file_then_replaces_the_old_one() {
        let dir = std::env::temp_dir().join(format!("vigil-self-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (target, current) = (dir.join("new.AppImage"), dir.join("Vigil.AppImage"));
        std::fs::write(&current, "old").unwrap();
        let url = serve(b"the new version");
        let good = hex(&Sha256::digest(b"the new version"));
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let get =
            |expected: &str| rt::block_on(download(&client, &url, 15, expected, &target, |_| {}));

        assert!(get(&"0".repeat(64)).is_err());
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "nothing left behind"
        );

        get(&good).unwrap();
        assert_eq!(sha256_of(&target).unwrap(), good);
        replace_file(&target, &current).unwrap();
        assert_eq!(
            std::fs::read_to_string(&current).unwrap(),
            "the new version"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&current).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The real releases (network): `cargo test -p vigil-app -- --ignored`.
    #[test]
    #[ignore]
    fn reads_the_real_releases() {
        let (version, names) = rt::block_on(async {
            let client = client().unwrap();
            let list: Vec<Release> = get(&client, API).await.unwrap().json().await.unwrap();
            let (v, r) = newest(&list, &Version::new(0, 1, 0), true).unwrap();
            let sums = r.assets.iter().find(|a| a.name == SUMS).unwrap();
            assert!(sums.browser_download_url.starts_with(DOWNLOADS));
            let sums = get(&client, &sums.browser_download_url)
                .await
                .unwrap()
                .text()
                .await
                .unwrap();
            for i in [Install::Windows, Install::AppImage(PathBuf::new())] {
                let name = asset_name(&i, &v).unwrap();
                assert!(checksum(&sums, &name).is_some(), "{name}");
                assert!(r.assets.iter().any(|a| a.name == name), "{name}");
            }
            (v, r.assets.len())
        });
        println!("{version}: {names} files");
    }
}
