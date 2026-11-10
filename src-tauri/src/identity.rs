//! Identity cards of running apps: local facts (version resource, signature,
//! installed program), the package manager's description, and an optional
//! description from Wikidata / Wikipedia. Nothing here runs per tick: cards
//! are built when an app is opened, and a slow background pass only checks
//! new executables to flag the ones worth a second look.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use vigil_core::catalog;
use vigil_core::i18n::{self, Lang};
use vigil_core::identity::{self as id, Caution, ExeFacts, OnlineDescription, SignState};
use vigil_core::model::AppGroup;
use vigil_core::software;
use vigil_core::tr;

use crate::AppState;

const SETTINGS_FILE: &str = "identity.json";
const ONLINE_FILE: &str = "identity-online.json";
/// Executables remembered (path + modified time); about 1 KB each.
const MAX_FACTS: usize = 512;
const FOUND_FOR_MS: u64 = 30 * 24 * 3600 * 1000;
const NOT_FOUND_FOR_MS: u64 = 7 * 24 * 3600 * 1000;
/// At most one online lookup every 2 s, whoever asks.
const LOOKUP_GAP: Duration = Duration::from_secs(2);
const PASS_START: Duration = Duration::from_secs(45);
const PASS_EVERY: Duration = Duration::from_secs(60);
/// Between two executables checked by the background pass: never a burst.
const PASS_STEP: Duration = Duration::from_millis(150);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn lang() -> &'static str {
    match i18n::current() {
        Lang::Fr => "fr",
        Lang::En => "en",
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IdentitySettings {
    /// Look up a description online for apps nothing else describes (off by default).
    pub online_auto: bool,
}

#[derive(Default)]
struct FactsCache {
    map: HashMap<String, (u64, ExeFacts)>,
    order: VecDeque<String>,
}

pub struct IdentityState {
    dir: Option<PathBuf>,
    facts: Mutex<FactsCache>,
    online: Mutex<HashMap<String, OnlineDescription>>,
    /// "manager:id" → the package manager's description (None: it has none).
    winget: Mutex<HashMap<String, Option<String>>>,
    settings: Mutex<IdentitySettings>,
    /// App key → why it deserves a second look.
    flags: Mutex<BTreeMap<String, String>>,
    last_lookup: tokio::sync::Mutex<Option<Instant>>,
    client: Client,
}

impl IdentityState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app.path().app_data_dir().ok();
        let read = |name: &str| {
            dir.as_ref()
                .and_then(|d| std::fs::read_to_string(d.join(name)).ok())
        };
        let settings = read(SETTINGS_FILE)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let now = now_ms();
        let online: HashMap<String, OnlineDescription> = read(ONLINE_FILE)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let online = online
            .into_iter()
            .filter(|(_, d)| !expired(d, now))
            .collect();
        // Only the product name goes out; the user agent says nothing about the user.
        let client = Client::builder()
            .user_agent("Vigil (desktop app)")
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_default();
        Self {
            dir,
            facts: Mutex::default(),
            online: Mutex::new(online),
            winget: Mutex::default(),
            settings: Mutex::new(settings),
            flags: Mutex::default(),
            last_lookup: tokio::sync::Mutex::new(None),
            client,
        }
    }

    fn save<T: Serialize>(&self, name: &str, value: &T) {
        if let Some(dir) = &self.dir {
            let _ = std::fs::create_dir_all(dir);
            if let Ok(text) = serde_json::to_string(value) {
                let _ = std::fs::write(dir.join(name), text);
            }
        }
    }

    /// Facts for an executable, read once per (path, modified time).
    fn facts_for(&self, path: &str) -> ExeFacts {
        let mtime = std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or_default();
        if let Ok(cache) = self.facts.lock() {
            if let Some((m, f)) = cache.map.get(path) {
                if *m == mtime {
                    return f.clone();
                }
            }
        }
        let facts = id::read_facts(path);
        if let Ok(mut cache) = self.facts.lock() {
            if cache
                .map
                .insert(path.to_owned(), (mtime, facts.clone()))
                .is_none()
            {
                cache.order.push_back(path.to_owned());
            }
            while cache.order.len() > MAX_FACTS {
                if let Some(old) = cache.order.pop_front() {
                    cache.map.remove(&old);
                }
            }
        }
        facts
    }

    fn cached_facts(&self, path: &str) -> bool {
        self.facts
            .lock()
            .map(|c| c.map.contains_key(path))
            .unwrap_or(false)
    }

    fn online_for(&self, query: &str) -> Option<OnlineDescription> {
        let key = online_key(query);
        let now = now_ms();
        self.online
            .lock()
            .ok()?
            .get(&key)
            .filter(|d| !expired(d, now))
            .cloned()
    }
}

fn online_key(query: &str) -> String {
    format!("{}:{}", lang(), query.to_lowercase())
}

fn expired(d: &OnlineDescription, now: u64) -> bool {
    let keep = if d.found {
        FOUND_FOR_MS
    } else {
        NOT_FOUND_FOR_MS
    };
    now.saturating_sub(d.fetched_ms) > keep
}

// ---------- building a card ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageRef {
    manager: String,
    id: String,
    name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppIdentity {
    key: String,
    name: String,
    facts: Option<ExeFacts>,
    /// Vigil's own description of this app, when it knows it.
    catalog: Option<String>,
    package: Option<PackageRef>,
    package_description: Option<String>,
    /// The package manager was already asked (even if it had nothing to say).
    package_checked: bool,
    online: Option<OnlineDescription>,
    /// What an online lookup would search, if anything is worth searching.
    online_query: Option<String>,
    synthesis: String,
    caution: Option<Caution>,
    /// Vigil, the package manager or the installed programs know it.
    known: bool,
    checked_ms: u64,
}

/// The app's main executable: its root process with the most memory.
fn main_exe(app: &AppGroup) -> Option<String> {
    app.processes
        .iter()
        .filter(|p| p.exe.is_some())
        .max_by_key(|p| (p.depth == 0, p.memory))
        .and_then(|p| p.exe.as_deref().map(str::to_owned))
}

fn find_app(app: &AppHandle, key: &str) -> Option<(String, Option<String>)> {
    let state = app.state::<Arc<AppState>>();
    let latest = state.latest.lock().ok()?;
    let found = latest
        .as_ref()?
        .snapshot
        .apps
        .iter()
        .find(|a| a.key == key)?;
    Some((found.display_name.clone(), main_exe(found)))
}

fn build(app: &AppHandle, key: &str) -> Option<AppIdentity> {
    let (name, exe) = find_app(app, key)?;
    let state = app.state::<IdentityState>();
    let facts = exe.as_deref().map(|p| state.facts_for(p));
    let catalog = catalog::lookup_key(key).map(|k| k.description().to_owned());
    let package = facts
        .as_ref()
        .and_then(|f| f.installed.as_ref())
        .and_then(|i| {
            app.state::<crate::software::SoftwareState>()
                .find_package(&i.name)
        })
        .map(|p| PackageRef {
            manager: p.manager,
            id: p.id,
            name: p.name,
        });
    let (package_description, package_checked) = package
        .as_ref()
        .and_then(|p| {
            state
                .winget
                .lock()
                .ok()?
                .get(&format!("{}:{}", p.manager, p.id))
                .cloned()
        })
        .map(|d| (d, true))
        .unwrap_or((None, false));
    let online_query = id::online_query(&name, facts.as_ref());
    let online = online_query.as_deref().and_then(|q| state.online_for(q));
    let known = catalog.is_some()
        || package.is_some()
        || facts.as_ref().is_some_and(|f| f.installed.is_some());
    let caution = facts.as_ref().and_then(|f| id::caution(f, known));
    let synthesis = id::synthesize(&id::Sources {
        name: &name,
        facts: facts.as_ref(),
        catalog: catalog.as_deref(),
        winget: package_description.as_deref(),
        online: online.as_ref(),
    });
    Some(AppIdentity {
        key: key.to_owned(),
        name,
        facts,
        catalog,
        package,
        package_description,
        package_checked,
        online,
        online_query,
        synthesis,
        caution,
        known,
        checked_ms: now_ms(),
    })
}

async fn build_async(app: AppHandle, key: String) -> Result<Option<AppIdentity>, String> {
    tauri::async_runtime::spawn_blocking(move || build(&app, &key))
        .await
        .map_err(|e| e.to_string())
}

// ---------- commands ----------

#[tauri::command]
pub async fn app_identity(key: String, app: AppHandle) -> Result<Option<AppIdentity>, String> {
    build_async(app, key).await
}

/// Asks the package manager for its description of the app (a few seconds).
#[tauri::command]
pub async fn app_identity_package(
    key: String,
    app: AppHandle,
) -> Result<Option<AppIdentity>, String> {
    let Some(card) = build_async(app.clone(), key.clone()).await? else {
        return Ok(None);
    };
    if let (Some(p), false) = (&card.package, card.package_checked) {
        let (manager, pkg) = (p.manager.clone(), p.id.clone());
        let description = tauri::async_runtime::spawn_blocking(move || {
            software::by_id(&manager)
                .and_then(|s| s.details(&pkg).ok())
                .and_then(|fields| {
                    fields
                        .into_iter()
                        .find(|f| {
                            f.label.to_lowercase().contains("description")
                                && !f.value.trim().is_empty()
                        })
                        .map(|f| f.value)
                })
        })
        .await
        .map_err(|e| e.to_string())?;
        if let Ok(mut w) = app.state::<IdentityState>().winget.lock() {
            w.insert(format!("{}:{}", p.manager, p.id), description);
        }
    }
    build_async(app, key).await
}

/// Looks the app up on Wikidata / Wikipedia (only its product name is sent).
#[tauri::command]
pub async fn app_identity_online(
    key: String,
    force: bool,
    app: AppHandle,
) -> Result<Option<AppIdentity>, String> {
    let Some(card) = build_async(app.clone(), key.clone()).await? else {
        return Ok(None);
    };
    let Some(query) = card.online_query.clone() else {
        return Ok(Some(card));
    };
    let state = app.state::<IdentityState>();
    if !force && card.online.is_some() {
        return Ok(Some(card));
    }
    {
        let mut last = state.last_lookup.lock().await;
        if let Some(t) = *last {
            if let Some(wait) = LOOKUP_GAP.checked_sub(t.elapsed()) {
                tokio::time::sleep(wait).await;
            }
        }
        *last = Some(Instant::now());
    }
    let found = lookup(&state.client, &query, lang()).await?;
    let snapshot = {
        let Ok(mut online) = state.online.lock() else {
            return Ok(Some(card));
        };
        online.insert(online_key(&query), found);
        online.clone()
    };
    state.save(ONLINE_FILE, &snapshot);
    build_async(app, key).await
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExeIdentity {
    pid: u32,
    description: Option<String>,
    company: Option<String>,
    signer: Option<String>,
    sign_state: SignState,
}

/// Description, publisher and signature of the given processes (process table tooltips).
#[tauri::command]
pub async fn exe_identities(pids: Vec<u32>, app: AppHandle) -> Result<Vec<ExeIdentity>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let exes: Vec<(u32, String)> = {
            let state = app.state::<Arc<AppState>>();
            let Ok(latest) = state.latest.lock() else {
                return Vec::new();
            };
            let Some(report) = latest.as_ref() else {
                return Vec::new();
            };
            report
                .snapshot
                .apps
                .iter()
                .flat_map(|a| &a.processes)
                .filter(|p| pids.contains(&p.pid))
                .filter_map(|p| Some((p.pid, p.exe.as_deref()?.to_owned())))
                .collect()
        };
        let state = app.state::<IdentityState>();
        exes.into_iter()
            .map(|(pid, exe)| {
                let f = state.facts_for(&exe);
                ExeIdentity {
                    pid,
                    description: f.version.description,
                    company: f.version.company,
                    signer: f.signature.signer,
                    sign_state: f.signature.state,
                }
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn identity_settings(state: State<'_, IdentityState>) -> IdentitySettings {
    state.settings.lock().map(|s| *s).unwrap_or_default()
}

#[tauri::command]
pub fn identity_set_settings(settings: IdentitySettings, app: AppHandle) -> IdentitySettings {
    let state = app.state::<IdentityState>();
    if let Ok(mut s) = state.settings.lock() {
        *s = settings;
    }
    state.save(SETTINGS_FILE, &settings);
    let _ = app.emit("identity-settings", settings);
    settings
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IdentityFlag {
    key: String,
    reason: String,
}

fn flag_list(flags: &BTreeMap<String, String>) -> Vec<IdentityFlag> {
    flags
        .iter()
        .map(|(k, r)| IdentityFlag {
            key: k.clone(),
            reason: r.clone(),
        })
        .collect()
}

/// Apps whose executable deserves a second look.
#[tauri::command]
pub fn identity_flags(state: State<'_, IdentityState>) -> Vec<IdentityFlag> {
    state
        .flags
        .lock()
        .map(|f| flag_list(&f))
        .unwrap_or_default()
}

// ---------- background pass ----------

/// Checks new executables slowly (one every 150 ms, every minute) so the
/// "À vérifier" pill can show on the Apps list without opening each app.
pub fn start_watcher(app: &AppHandle) {
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-identity".into())
        .spawn(move || {
            thread::sleep(PASS_START);
            loop {
                pass(&app);
                thread::sleep(PASS_EVERY);
            }
        });
}

fn pass(app: &AppHandle) {
    let apps: Vec<(String, String)> = {
        let state = app.state::<Arc<AppState>>();
        let Ok(latest) = state.latest.lock() else {
            return;
        };
        let Some(report) = latest.as_ref() else {
            return;
        };
        report
            .snapshot
            .apps
            .iter()
            .filter_map(|a| Some((a.key.clone(), main_exe(a)?)))
            .collect()
    };
    let state = app.state::<IdentityState>();
    let mut flags = BTreeMap::new();
    for (key, exe) in apps {
        let fresh = !state.cached_facts(&exe);
        let facts = state.facts_for(&exe);
        if fresh {
            thread::sleep(PASS_STEP);
        }
        // Installed programs are already ruled out by `caution`; the catalog too.
        let known = catalog::lookup_key(&key).is_some();
        if let Some(c) = id::caution(&facts, known) {
            flags.insert(key, c.reason);
        }
    }
    let changed = {
        let Ok(mut current) = state.flags.lock() else {
            return;
        };
        let changed = *current != flags;
        *current = flags.clone();
        changed
    };
    if changed {
        let _ = app.emit("identity-flags", flag_list(&flags));
    }
}

// ---------- online lookup ----------

async fn get_text(client: &Client, url: Url) -> Result<String, String> {
    let response = client.get(url).send().await.map_err(network_error)?;
    if !response.status().is_success() {
        return Err(tr!(
            format!("The encyclopedia answered {}.", response.status()),
            format!("L'encyclopédie a répondu {}.", response.status())
        ));
    }
    response.text().await.map_err(network_error)
}

fn network_error(e: reqwest::Error) -> String {
    tr!(
        format!("Couldn't reach Wikidata / Wikipedia ({e})."),
        format!("Impossible de joindre Wikidata / Wikipédia ({e}).")
    )
}

async fn lookup(client: &Client, query: &str, lang: &str) -> Result<OnlineDescription, String> {
    let mut result = OnlineDescription {
        query: query.to_owned(),
        lang: lang.to_owned(),
        fetched_ms: now_ms(),
        ..Default::default()
    };
    let api = "https://www.wikidata.org/w/api.php";
    // Product names are the same in every language: search the English labels.
    let search = Url::parse_with_params(
        api,
        &[
            ("action", "wbsearchentities"),
            ("search", query),
            ("language", "en"),
            ("uselang", lang),
            ("type", "item"),
            ("limit", "7"),
            ("format", "json"),
        ],
    )
    .map_err(|e| e.to_string())?;
    let Some((qid, label)) = id::pick_wikidata(&get_text(client, search).await?, query) else {
        return Ok(result);
    };
    let languages = format!("{lang}|en");
    let sites = format!("{lang}wiki|enwiki");
    let entity = Url::parse_with_params(
        api,
        &[
            ("action", "wbgetentities"),
            ("ids", qid.as_str()),
            ("props", "descriptions|sitelinks"),
            ("languages", languages.as_str()),
            ("sitefilter", sites.as_str()),
            ("format", "json"),
        ],
    )
    .map_err(|e| e.to_string())?;
    let (description, article) =
        id::parse_entity(&get_text(client, entity).await?, &qid, lang).unwrap_or_default();
    result.found = true;
    result.title = Some(label);
    result.description = description;
    result.url = Some(format!("https://www.wikidata.org/wiki/{qid}"));
    result.source = Some("Wikidata".into());
    if let Some((alang, title)) = article {
        if let Ok(mut url) = Url::parse(&format!(
            "https://{alang}.wikipedia.org/api/rest_v1/page/summary/"
        )) {
            if let Ok(mut segments) = url.path_segments_mut() {
                segments.pop_if_empty().push(&title.replace(' ', "_"));
            }
            // A missing summary is not an error: the Wikidata description stays.
            if let Ok(text) = get_text(client, url).await {
                if let Some((extract, page)) = id::parse_summary(&text) {
                    result.extract = Some(extract);
                    result.url = page.or(result.url);
                    result.source = Some("Wikipedia".into());
                }
            }
        }
    }
    Ok(result)
}
