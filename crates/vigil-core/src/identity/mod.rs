//! An app's "identity card": what Windows already knows about an executable
//! (its version resource, its digital signature, where it lives, which
//! installed program it belongs to), turned into plain words, plus an
//! optional description looked up on Wikidata / Wikipedia.
//!
//! Everything here is pure and tested; the Windows calls live in
//! `windows.rs`, the network calls in the app (src-tauri/src/identity.rs).

use serde::{Deserialize, Serialize};

use crate::tr;

#[cfg(windows)]
mod windows;

/// The version resource of an executable (what Task Manager calls
/// "Description", and the Details tab of the file's properties).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    pub description: Option<String>,
    pub product: Option<String>,
    pub company: Option<String>,
    pub version: Option<String>,
    pub original_name: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignState {
    /// A valid Authenticode signature (embedded or through a Windows catalog).
    Signed,
    Unsigned,
    /// A signature that doesn't match the file: it was changed after signing.
    Invalid,
    /// Couldn't be checked (access denied, file gone, not Windows…).
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub state: SignState,
    pub signer: Option<String>,
    /// Signed through a Windows catalog (most of Windows' own files).
    pub catalog: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Location {
    /// C:\Windows and below.
    Windows,
    ProgramFiles,
    /// %LOCALAPPDATA%\Programs: per-user installs (VS Code, Discord…).
    UserPrograms,
    /// Elsewhere in AppData: where updaters and some apps live, and malware too.
    AppData,
    Temp,
    Downloads,
    Removable,
    #[default]
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledProgram {
    pub name: String,
    pub publisher: Option<String>,
}

/// What the local machine says about one executable.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExeFacts {
    pub path: String,
    pub version: VersionInfo,
    pub signature: Signature,
    pub location: Location,
    pub installed: Option<InstalledProgram>,
}

/// A description found online.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineDescription {
    /// What was searched (a product name, never a path).
    pub query: String,
    pub found: bool,
    pub title: Option<String>,
    /// Wikidata's one-line description ("web browser developed by Google").
    pub description: Option<String>,
    /// The first sentences of the Wikipedia article.
    pub extract: Option<String>,
    pub url: Option<String>,
    /// "Wikipedia" or "Wikidata".
    pub source: Option<String>,
    pub lang: String,
    pub fetched_ms: u64,
}

/// Why an app deserves a second look.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Caution {
    pub reason: String,
    pub advice: String,
}

// ---------- local facts ----------

/// Reads everything the machine knows about `path` (Windows only; elsewhere
/// only the location is filled in).
pub fn read_facts(path: &str) -> ExeFacts {
    #[cfg(windows)]
    {
        windows::read_facts(path)
    }
    #[cfg(not(windows))]
    {
        ExeFacts {
            path: path.to_owned(),
            location: classify(path, &PathEnv::current(), false),
            ..Default::default()
        }
    }
}

/// Folders used to place an executable, lowercase with backslashes.
#[derive(Debug, Clone, Default)]
pub struct PathEnv {
    pub windir: Option<String>,
    pub program_files: Vec<String>,
    pub local_appdata: Option<String>,
    pub appdata: Option<String>,
    pub temp: Vec<String>,
    pub profile: Option<String>,
}

fn norm(p: &str) -> String {
    let mut s = p.replace('/', "\\").to_lowercase();
    while s.ends_with('\\') {
        s.pop();
    }
    s
}

fn under(path: &str, dir: &str) -> bool {
    !dir.is_empty() && path.starts_with(dir) && path[dir.len()..].starts_with('\\')
}

impl PathEnv {
    pub fn current() -> Self {
        let var = |k: &str| {
            std::env::var(k)
                .ok()
                .filter(|v| !v.is_empty())
                .map(|v| norm(&v))
        };
        let mut program_files: Vec<String> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .iter()
            .filter_map(|k| var(k))
            .collect();
        program_files.dedup();
        let local_appdata = var("LOCALAPPDATA");
        let mut temp: Vec<String> = ["TEMP", "TMP"].iter().filter_map(|k| var(k)).collect();
        if let Some(l) = &local_appdata {
            temp.push(format!("{l}\\temp"));
        }
        if let Some(w) = var("WINDIR") {
            temp.push(format!("{w}\\temp"));
        }
        temp.sort();
        temp.dedup();
        Self {
            windir: var("WINDIR"),
            program_files,
            local_appdata,
            appdata: var("APPDATA"),
            temp,
            profile: var("USERPROFILE"),
        }
    }
}

/// Where an executable lives, from the most telling place to the least.
pub fn classify(path: &str, env: &PathEnv, removable: bool) -> Location {
    let p = norm(path);
    if env.temp.iter().any(|t| under(&p, t)) {
        return Location::Temp;
    }
    if let Some(profile) = &env.profile {
        if under(&p, &format!("{profile}\\downloads")) {
            return Location::Downloads;
        }
    }
    if let Some(l) = &env.local_appdata {
        if under(&p, &format!("{l}\\programs")) {
            return Location::UserPrograms;
        }
    }
    if [&env.local_appdata, &env.appdata]
        .into_iter()
        .flatten()
        .any(|d| under(&p, d))
    {
        return Location::AppData;
    }
    if env.windir.as_deref().is_some_and(|w| under(&p, w)) {
        return Location::Windows;
    }
    if env.program_files.iter().any(|d| under(&p, d)) {
        return Location::ProgramFiles;
    }
    if removable {
        return Location::Removable;
    }
    Location::Other
}

/// The installed program an executable belongs to: the entry whose install
/// folder contains it (the deepest one wins, e.g. a suite and one of its parts).
pub fn match_installed<'a>(
    path: &str,
    programs: &'a [(InstalledProgram, String)],
) -> Option<&'a InstalledProgram> {
    let p = norm(path);
    programs
        .iter()
        .filter(|(_, dir)| {
            let d = norm(dir);
            // A drive root or a bare system folder says nothing about the program.
            d.len() > 3 && d.matches('\\').count() >= 1 && under(&p, &d)
        })
        .max_by_key(|(_, dir)| dir.len())
        .map(|(prog, _)| prog)
}

// ---------- verdicts ----------

/// "À vérifier": an executable nobody vouches for (not signed, or signed but
/// changed since), unknown to Windows' installed programs, winget and Vigil's
/// catalog, running from a place where downloads and droppers land. Gentle
/// on purpose: plenty of honest tools look like this.
pub fn caution(facts: &ExeFacts, known: bool) -> Option<Caution> {
    let risky_place = matches!(
        facts.location,
        Location::Temp | Location::AppData | Location::Downloads
    );
    let doubtful = matches!(
        facts.signature.state,
        SignState::Unsigned | SignState::Invalid
    );
    if known || !risky_place || !doubtful || facts.installed.is_some() {
        return None;
    }
    let place = location_words(facts.location);
    let reason = match facts.signature.state {
        SignState::Invalid => tr!(
            format!("Its digital signature doesn't match the file (it was changed after signing), it isn't an installed program, and it runs from {place}."),
            format!("Sa signature numérique ne correspond plus au fichier (il a été modifié après sa signature), ce n'est pas un programme installé, et il tourne depuis {place}.")
        ),
        _ => tr!(
            format!("It isn't digitally signed, it isn't an installed program, and it runs from {place}. Many small honest tools look like this, but so does unwanted software."),
            format!("Il n'est pas signé numériquement, ce n'est pas un programme installé, et il tourne depuis {place}. Beaucoup de petits outils honnêtes sont dans ce cas, mais aussi des logiciels indésirables.")
        ),
    };
    let advice = tr!(
        "If you don't know where it comes from: check its publisher in the file's properties, then run a scan with Windows Security (Virus & threat protection). On a work PC, ask IT.",
        "Si vous ne savez pas d'où il vient : regardez son éditeur dans les propriétés du fichier, puis lancez une analyse avec Sécurité Windows (Protection contre les virus et menaces). Sur un PC professionnel, demandez au service informatique."
    )
    .to_owned();
    Some(Caution { reason, advice })
}

fn location_words(l: Location) -> &'static str {
    match l {
        Location::Temp => tr!("a temporary folder", "un dossier temporaire"),
        Location::Downloads => tr!("the Downloads folder", "le dossier Téléchargements"),
        Location::AppData => tr!("your AppData folder", "votre dossier AppData"),
        Location::UserPrograms => tr!("your programs folder", "votre dossier de programmes"),
        Location::Windows => tr!("the Windows folder", "le dossier Windows"),
        Location::ProgramFiles => tr!("Program Files", "Program Files"),
        Location::Removable => tr!("a removable drive", "un lecteur amovible"),
        Location::Other => tr!("another folder", "un autre dossier"),
    }
}

fn sentence(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    let mut chars = s.chars();
    let first = chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_default();
    let mut out = format!("{first}{}", chars.as_str());
    if !out.ends_with(['.', '!', '?', '…']) {
        out.push('.');
    }
    out
}

/// The best plain description available, in order of trust: Vigil's own
/// catalog, the package manager, the online encyclopedia, the file itself.
pub struct Sources<'a> {
    pub name: &'a str,
    pub facts: Option<&'a ExeFacts>,
    pub catalog: Option<&'a str>,
    pub winget: Option<&'a str>,
    pub online: Option<&'a OnlineDescription>,
}

/// "C'est Google Chrome, édité par Google LLC. Navigateur web… Signé par Google LLC."
pub fn synthesize(s: &Sources) -> String {
    let v = s.facts.map(|f| &f.version);
    let product = v
        .and_then(|v| v.product.clone().or_else(|| v.description.clone()))
        .map(|p| clean_product(&p))
        .filter(|p| !p.is_empty() && !is_generic_product(p))
        .unwrap_or_else(|| s.name.to_owned());
    let company = v
        .and_then(|v| v.company.clone())
        .or_else(|| {
            s.facts
                .and_then(|f| f.installed.as_ref()?.publisher.clone())
        })
        .or_else(|| s.facts.and_then(|f| f.signature.signer.clone()))
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty());

    let mut parts = vec![match &company {
        Some(c) => tr!(
            format!("It is {product}, published by {c}."),
            format!("C'est {product}, édité par {c}.")
        ),
        None => tr!(format!("It is {product}."), format!("C'est {product}.")),
    }];

    let online = s.online.filter(|o| o.found).and_then(|o| {
        o.extract
            .as_deref()
            .or(o.description.as_deref())
            .map(str::to_owned)
    });
    let file_desc = v
        .and_then(|v| v.description.clone())
        .filter(|d| !d.eq_ignore_ascii_case(&product) && !d.trim().is_empty());
    if let Some(d) = s
        .catalog
        .map(str::to_owned)
        .or_else(|| s.winget.map(str::to_owned))
        .or(online)
        .or(file_desc)
    {
        parts.push(sentence(&d));
    }

    if let Some(f) = s.facts {
        match (f.signature.state, &f.signature.signer) {
            (SignState::Signed, Some(signer)) => parts.push(tr!(
                format!("Digitally signed by {signer}."),
                format!("Signé numériquement par {signer}.")
            )),
            (SignState::Signed, None) => parts.push(tr!("Digitally signed.", "Signé numériquement.").to_owned()),
            (SignState::Unsigned, _) => parts.push(tr!("It isn't digitally signed.", "Il n'est pas signé numériquement.").to_owned()),
            (SignState::Invalid, _) => parts.push(
                tr!(
                    "Its digital signature isn't valid: the file was changed after being signed.",
                    "Sa signature numérique n'est pas valide : le fichier a été modifié après sa signature."
                )
                .to_owned(),
            ),
            (SignState::Unknown, _) => {}
        }
    }
    parts.join(" ")
}

/// Drops ® ™ (R) (TM), version numbers and installer words from a product name.
pub fn clean_product(name: &str) -> String {
    let mut s = name.replace(['®', '™', '©'], "");
    for t in ["(R)", "(r)", "(TM)", "(tm)", "(C)"] {
        s = s.replace(t, "");
    }
    let words: Vec<&str> = s
        .split_whitespace()
        .filter(|w| {
            let lw = w.to_lowercase();
            let version_like = lw
                .trim_start_matches('v')
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.')
                && lw.chars().any(|c| c.is_ascii_digit());
            !version_like
                && !matches!(
                    lw.as_str(),
                    "x64" | "x86" | "(x64)" | "(x86)" | "64-bit" | "32-bit" | "setup" | "installer"
                )
        })
        .collect();
    words.join(" ").trim().to_owned()
}

/// Product names that say nothing about the program itself.
fn is_generic_product(p: &str) -> bool {
    let l = p.to_lowercase();
    l.contains("windows operating system") || l == "microsoft windows" || l == "windows"
}

/// What to search online for an app, if anything worth searching.
pub fn online_query(name: &str, facts: Option<&ExeFacts>) -> Option<String> {
    let from_file = facts.and_then(|f| {
        f.version
            .product
            .clone()
            .or_else(|| f.version.description.clone())
    });
    let q = from_file
        .map(|p| clean_product(&p))
        .filter(|p| !p.is_empty() && !is_generic_product(p))
        .unwrap_or_else(|| clean_product(name));
    (q.chars().count() >= 2).then_some(q)
}

// ---------- Wikidata / Wikipedia answers ----------

const SOFTWARE_HINTS: &[&str] = &[
    "software",
    "application",
    "browser",
    "program",
    "client",
    "service",
    "antivirus",
    "editor",
    "framework",
    "runtime",
    "tool",
    "utility",
    "driver",
    "platform",
    "video game",
    "game engine",
    "messaging",
    "player",
    "manager",
    "suite",
    "ide",
    "compiler",
    "virtual",
    "logiciel",
    "navigateur",
    "programme",
    "outil",
    "jeu vidéo",
    "lecteur",
    "gestionnaire",
    "messagerie",
    "pilote",
    "plateforme",
];

const WRONG_KINDS: &[&str] = &[
    "disambiguation",
    "family name",
    "given name",
    "human",
    "film",
    "album",
    "song",
    "single",
    "television",
    "episode",
    "book",
    "novel",
    "village",
    "city",
    "river",
    "species",
    "genus",
    "homonymie",
    "nom de famille",
    "prénom",
    "chanson",
    "commune",
    "espèce",
];

/// Picks the entity that most likely is this software from a
/// `wbsearchentities` answer: `(id, label)`.
pub fn pick_wikidata(search_json: &str, query: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(search_json).ok()?;
    let q = query.to_lowercase();
    let mut best: Option<(i32, String, String)> = None;
    for item in v.get("search")?.as_array()? {
        let id = item.get("id")?.as_str()?.to_owned();
        let label = item
            .get("label")
            .or_else(|| {
                item.get("display")
                    .and_then(|d| d.get("label"))
                    .and_then(|l| l.get("value"))
            })
            .and_then(|l| l.as_str())
            .unwrap_or_default()
            .to_owned();
        let desc = item
            .get("description")
            .and_then(|d| d.as_str())
            .unwrap_or_default()
            .to_lowercase();
        let l = label.to_lowercase();
        let mut score = 0;
        if l == q {
            score += 3;
        } else if q.starts_with(&l) || l.starts_with(&q) {
            score += 1;
        }
        if SOFTWARE_HINTS.iter().any(|h| desc.contains(h)) {
            score += 2;
        }
        if WRONG_KINDS.iter().any(|w| desc.contains(w)) {
            score -= 4;
        }
        if score >= 3 && best.as_ref().is_none_or(|(s, _, _)| score > *s) {
            best = Some((score, id, label));
        }
    }
    best.map(|(_, id, label)| (id, label))
}

/// From a `wbgetentities` answer: the description in `lang` (else English)
/// and the Wikipedia article title in `lang` (else English) with its language.
/// An entity's description and its Wikipedia article `(language, title)`.
pub type EntityInfo = (Option<String>, Option<(String, String)>);

pub fn parse_entity(entity_json: &str, id: &str, lang: &str) -> Option<EntityInfo> {
    let v: serde_json::Value = serde_json::from_str(entity_json).ok()?;
    let e = v.get("entities")?.get(id)?;
    let text = |obj: Option<&serde_json::Value>, key: &str, field: &str| {
        obj.and_then(|o| o.get(key))
            .and_then(|d| d.get(field))
            .and_then(|s| s.as_str())
            .map(str::to_owned)
    };
    let descriptions = e.get("descriptions");
    let description =
        text(descriptions, lang, "value").or_else(|| text(descriptions, "en", "value"));
    let sitelinks = e.get("sitelinks");
    let article = text(sitelinks, &format!("{lang}wiki"), "title")
        .map(|t| (lang.to_owned(), t))
        .or_else(|| text(sitelinks, "enwiki", "title").map(|t| ("en".to_owned(), t)));
    Some((description, article))
}

/// From a Wikipedia REST `page/summary` answer: the first two sentences and
/// the article's address. Disambiguation pages are refused.
pub fn parse_summary(summary_json: &str) -> Option<(String, Option<String>)> {
    let v: serde_json::Value = serde_json::from_str(summary_json).ok()?;
    if v.get("type").and_then(|t| t.as_str()) == Some("disambiguation") {
        return None;
    }
    let extract = v.get("extract")?.as_str()?.trim();
    if extract.is_empty() {
        return None;
    }
    let url = v
        .get("content_urls")
        .and_then(|c| c.get("desktop"))
        .and_then(|d| d.get("page"))
        .and_then(|p| p.as_str())
        .map(str::to_owned);
    Some((first_sentences(extract, 2), url))
}

/// The first `n` sentences, without cutting on abbreviations like "Inc." too eagerly.
fn first_sentences(text: &str, n: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        out.push(*c);
        if matches!(c, '.' | '!' | '?') {
            let next_space = chars.get(i + 1).is_none_or(|c| c.is_whitespace());
            let next_upper = chars.get(i + 2).is_none_or(|c| c.is_uppercase());
            let prev_word: String = out
                .trim_end_matches(['.', '!', '?'])
                .rsplit(' ')
                .next()
                .unwrap_or_default()
                .to_owned();
            let abbreviation =
                prev_word.len() <= 3 && prev_word.chars().next().is_some_and(|c| c.is_uppercase());
            if next_space && next_upper && !abbreviation {
                count += 1;
                if count == n {
                    break;
                }
            }
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> PathEnv {
        PathEnv {
            windir: Some("c:\\windows".into()),
            program_files: vec!["c:\\program files".into(), "c:\\program files (x86)".into()],
            local_appdata: Some("c:\\users\\ann\\appdata\\local".into()),
            appdata: Some("c:\\users\\ann\\appdata\\roaming".into()),
            temp: vec![
                "c:\\users\\ann\\appdata\\local\\temp".into(),
                "c:\\windows\\temp".into(),
            ],
            profile: Some("c:\\users\\ann".into()),
        }
    }

    #[test]
    fn places_executables() {
        let e = env();
        let c = |p: &str| classify(p, &e, false);
        assert_eq!(c(r"C:\Windows\System32\svchost.exe"), Location::Windows);
        assert_eq!(c(r"C:\Windows\Temp\x.exe"), Location::Temp);
        assert_eq!(
            c(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            Location::ProgramFiles
        );
        assert_eq!(
            c(r"C:\Program Files (x86)\Foo\foo.exe"),
            Location::ProgramFiles
        );
        assert_eq!(
            c(r"C:\Users\Ann\AppData\Local\Programs\Microsoft VS Code\Code.exe"),
            Location::UserPrograms
        );
        assert_eq!(
            c(r"C:\Users\Ann\AppData\Local\Temp\7zS1\setup.exe"),
            Location::Temp
        );
        assert_eq!(
            c(r"C:\Users\Ann\AppData\Roaming\Zoom\bin\Zoom.exe"),
            Location::AppData
        );
        assert_eq!(c(r"C:\Users\Ann\Downloads\tool.exe"), Location::Downloads);
        assert_eq!(c(r"D:\tools\tool.exe"), Location::Other);
        assert_eq!(classify(r"E:\tool.exe", &e, true), Location::Removable);
        // "Program Files2" is not Program Files.
        assert_eq!(c(r"C:\Program Files2\x.exe"), Location::Other);
    }

    #[test]
    fn finds_the_installed_program() {
        let progs = vec![
            (
                InstalledProgram {
                    name: "Suite".into(),
                    publisher: None,
                },
                r"C:\Program Files\Acme".to_owned(),
            ),
            (
                InstalledProgram {
                    name: "Suite Editor".into(),
                    publisher: None,
                },
                r"C:\Program Files\Acme\Editor\".to_owned(),
            ),
            (
                InstalledProgram {
                    name: "Root".into(),
                    publisher: None,
                },
                r"C:\".to_owned(),
            ),
        ];
        let m = |p: &str| match_installed(p, &progs).map(|p| p.name.clone());
        assert_eq!(
            m(r"C:\Program Files\Acme\Editor\ed.exe").as_deref(),
            Some("Suite Editor")
        );
        assert_eq!(
            m(r"C:\Program Files\Acme\acme.exe").as_deref(),
            Some("Suite")
        );
        assert_eq!(m(r"C:\Other\x.exe"), None);
    }

    fn facts(state: SignState, location: Location) -> ExeFacts {
        ExeFacts {
            path: "x".into(),
            signature: Signature {
                state,
                signer: None,
                catalog: false,
            },
            location,
            ..Default::default()
        }
    }

    #[test]
    fn caution_only_for_unvouched_files_in_risky_places() {
        assert!(caution(&facts(SignState::Unsigned, Location::Temp), false).is_some());
        assert!(caution(&facts(SignState::Invalid, Location::Downloads), false).is_some());
        assert!(caution(&facts(SignState::Unsigned, Location::AppData), false).is_some());
        // Signed, known, installed or in a normal place: nothing to say.
        assert!(caution(&facts(SignState::Signed, Location::Temp), false).is_none());
        assert!(caution(&facts(SignState::Unknown, Location::Temp), false).is_none());
        assert!(caution(&facts(SignState::Unsigned, Location::Temp), true).is_none());
        assert!(caution(&facts(SignState::Unsigned, Location::ProgramFiles), false).is_none());
        assert!(caution(&facts(SignState::Unsigned, Location::UserPrograms), false).is_none());
        let mut installed = facts(SignState::Unsigned, Location::AppData);
        installed.installed = Some(InstalledProgram {
            name: "Tool".into(),
            publisher: None,
        });
        assert!(caution(&installed, false).is_none());
    }

    #[test]
    fn writes_a_plain_sentence() {
        let mut f = facts(SignState::Signed, Location::ProgramFiles);
        f.signature.signer = Some("Google LLC".into());
        f.version = VersionInfo {
            description: Some("Google Chrome".into()),
            product: Some("Google Chrome".into()),
            company: Some("Google LLC".into()),
            ..Default::default()
        };
        let s = synthesize(&Sources {
            name: "chrome",
            facts: Some(&f),
            catalog: Some("web browser"),
            winget: None,
            online: None,
        });
        assert_eq!(s, "It is Google Chrome, published by Google LLC. Web browser. Digitally signed by Google LLC.");

        let bare = synthesize(&Sources {
            name: "mytool",
            facts: Some(&facts(SignState::Unsigned, Location::Temp)),
            catalog: None,
            winget: None,
            online: None,
        });
        assert_eq!(bare, "It is mytool. It isn't digitally signed.");
    }

    #[test]
    fn cleans_product_names() {
        assert_eq!(clean_product("Microsoft® Teams™"), "Microsoft Teams");
        assert_eq!(clean_product("Notepad++ 8.6.4 (x64)"), "Notepad++");
        assert_eq!(clean_product("7-Zip 24.08 x64 Setup"), "7-Zip");
        assert_eq!(
            online_query(
                "svchost",
                Some(&ExeFacts {
                    version: VersionInfo {
                        product: Some("Microsoft® Windows® Operating System".into()),
                        ..Default::default()
                    },
                    ..Default::default()
                })
            )
            .as_deref(),
            Some("svchost")
        );
    }

    const SEARCH: &str = r#"{"search":[
        {"id":"Q4116","label":"Chrome","description":"family name"},
        {"id":"Q777","label":"Google Chrome","description":"web browser developed by Google"},
        {"id":"Q999","label":"Google Chrome Frame","description":"plug-in"}
    ]}"#;

    #[test]
    fn picks_the_software_entity() {
        assert_eq!(
            pick_wikidata(SEARCH, "Google Chrome"),
            Some(("Q777".into(), "Google Chrome".into()))
        );
        assert_eq!(
            pick_wikidata(
                r#"{"search":[{"id":"Q1","label":"Mytool","description":"human"}]}"#,
                "Mytool"
            ),
            None
        );
        assert_eq!(pick_wikidata(r#"{"search":[]}"#, "x"), None);
        assert_eq!(pick_wikidata("not json", "x"), None);
    }

    const ENTITY: &str = r#"{"entities":{"Q777":{
        "descriptions":{"fr":{"language":"fr","value":"navigateur web de Google"},"en":{"language":"en","value":"web browser developed by Google"}},
        "sitelinks":{"enwiki":{"site":"enwiki","title":"Google Chrome"},"frwiki":{"site":"frwiki","title":"Google Chrome"}}
    }}}"#;

    #[test]
    fn reads_the_entity_in_the_right_language() {
        let (d, a) = parse_entity(ENTITY, "Q777", "fr").unwrap();
        assert_eq!(d.as_deref(), Some("navigateur web de Google"));
        assert_eq!(a, Some(("fr".into(), "Google Chrome".into())));
        let (d, a) = parse_entity(ENTITY, "Q777", "de").unwrap();
        assert_eq!(d.as_deref(), Some("web browser developed by Google"));
        assert_eq!(a, Some(("en".into(), "Google Chrome".into())));
    }

    #[test]
    fn reads_two_sentences_of_the_summary() {
        let json = r#"{"type":"standard","extract":"Google Chrome is a web browser developed by Google Inc. and released in 2008. It is the most used browser. It runs on Windows.",
            "content_urls":{"desktop":{"page":"https://en.wikipedia.org/wiki/Google_Chrome"}}}"#;
        let (text, url) = parse_summary(json).unwrap();
        assert_eq!(text, "Google Chrome is a web browser developed by Google Inc. and released in 2008. It is the most used browser.");
        assert_eq!(
            url.as_deref(),
            Some("https://en.wikipedia.org/wiki/Google_Chrome")
        );
        assert!(
            parse_summary(r#"{"type":"disambiguation","extract":"X may refer to:"}"#).is_none()
        );
    }
}
