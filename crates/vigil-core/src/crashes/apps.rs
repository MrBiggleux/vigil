//! Apps that crash, freeze or won't start: what Windows wrote about each time
//! (Application Error 1000, Application Hang 1002, .NET Runtime 1026,
//! SideBySide 33, Application Popup 26), read in plain language.
//!
//! The key to reading them: the "faulting module" is where the error was
//! *noticed*, not always where it was made. `KERNELBASE.dll` or `ntdll.dll`
//! only report an error the app raised; a graphics driver's DLL, an
//! antivirus hook or an add-in point outside the app; the app's own module
//! points to the app. The exception code says what kind of error it was.
//!
//! Paths are read (to tell the app's own modules from the others) but never
//! kept: only file names leave this module.

use std::collections::HashMap;

use serde::Serialize;

use super::{file_name, unescape, Ev, LoadBefore, Logs};
use crate::tr;

const MIN_MS: u64 = 60_000;
const DAY_MS: u64 = 86_400_000;
/// A .NET error and the Application Error it causes are this close.
const SAME_CRASH_MS: u64 = 2 * MIN_MS;
/// A crash this soon after the app started is a crash "at startup".
const STARTUP_SECS: u64 = 30;

// ---------- Facts ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FaultKind {
    Crash,
    /// Stopped responding and was closed.
    Hang,
    /// Could not start (a missing component).
    StartFailure,
}

/// One time an app crashed, froze or couldn't start.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppFault {
    pub at_ms: u64,
    pub kind: Option<FaultKind>,
    pub version: Option<String>,
    /// The faulting module's file name (never a path).
    pub module: Option<String>,
    pub module_version: Option<String>,
    /// The module sits in the app's own folder, or is the app itself.
    pub own_module: bool,
    pub code: Option<u32>,
    /// .NET: the exception's type ("System.IO.FileNotFoundException").
    pub dotnet: Option<String>,
    /// How long the process had been running.
    pub uptime_secs: Option<u64>,
    /// What was missing when it couldn't start ("VCRUNTIME140.dll").
    pub missing: Option<String>,
}

impl AppFault {
    pub fn kind(&self) -> FaultKind {
        self.kind.unwrap_or(FaultKind::Crash)
    }
}

/// "0x01DB3A7B2C4E5F10" (a FILETIME: 100 ns since 1601) → Unix ms.
fn filetime_ms(s: &str) -> Option<u64> {
    let hex = s.trim().trim_start_matches("0x").trim_start_matches("0X");
    let ft = u64::from_str_radix(hex, 16).ok()?;
    (ft / 10_000).checked_sub(11_644_473_600_000)
}

fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim();
    let hex = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .unwrap_or(s);
    u64::from_str_radix(hex, 16).ok().map(|v| v as u32)
}

fn folder(path: &str) -> String {
    path.rsplit_once(['\\', '/'])
        .map(|(dir, _)| dir.to_lowercase())
        .unwrap_or_default()
}

fn stem(name: &str) -> String {
    let lower = name.to_lowercase();
    lower
        .rsplit_once('.')
        .map(|(s, _)| s.to_owned())
        .unwrap_or(lower)
}

/// A file name ending in `ext` inside a sentence ("…because VCRUNTIME140.dll was not found").
fn token_ending(text: &str, ext: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || "\"'«»()[],;".contains(c))
        .map(|t| t.trim_end_matches(['.', ':']))
        .find(|t| t.to_lowercase().ends_with(ext) && t.len() > ext.len())
        .map(file_name)
}

/// One app and its faults.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppCrash {
    /// The executable's file name ("ms-teams.exe").
    pub app: String,
    pub crashes: u32,
    pub hangs: u32,
    pub start_failures: u32,
    /// The module that crashed most often.
    pub module: Option<String>,
    pub last_ms: u64,
    /// Newest first.
    pub faults: Vec<AppFault>,
}

/// Reads the app events of the Application log (and Application Popup 26 of
/// the System log, for apps that couldn't start).
pub(super) fn parse(logs: &Logs) -> Vec<AppCrash> {
    let mut by_app: HashMap<String, (String, Vec<AppFault>)> = HashMap::new();
    let mut dotnet: Vec<(String, u64, String)> = Vec::new();
    let mut add = |app: String, fault: AppFault| {
        if app.is_empty() {
            return;
        }
        by_app
            .entry(app.to_lowercase())
            .or_insert_with(|| (app.clone(), Vec::new()))
            .1
            .push(fault);
    };

    for ev in Ev::all(&logs.apps).chain(Ev::all(&logs.clues)) {
        let t = ev.time();
        let v = ev.values();
        // Named fields on recent Windows, positions on older ones.
        let get = |name: &str, i: usize| -> Option<String> {
            ev.field(name)
                .or_else(|| v.get(i).cloned())
                .filter(|s| !s.is_empty())
        };
        match (ev.provider(), ev.id()) {
            ("Application Error", 1000) => {
                let app_path = get("AppPath", 10).unwrap_or_default();
                let module_path = get("ModulePath", 11).unwrap_or_default();
                let app = get("AppName", 0).map(|a| file_name(&a)).unwrap_or_default();
                let module = get("ModuleName", 3)
                    .map(|m| file_name(&m))
                    .filter(|m| !m.eq_ignore_ascii_case("unknown"));
                let own = match &module {
                    Some(m) => {
                        stem(m) == stem(&app)
                            || (!app_path.is_empty()
                                && !module_path.is_empty()
                                && folder(&app_path) == folder(&module_path))
                    }
                    None => false,
                };
                let created = get("ProcessCreationTime", 9).and_then(|c| filetime_ms(&c));
                add(
                    app,
                    AppFault {
                        at_ms: t,
                        kind: Some(FaultKind::Crash),
                        version: get("AppVersion", 1),
                        module,
                        module_version: get("ModuleVersion", 4),
                        own_module: own,
                        code: get("ExceptionCode", 6).and_then(|c| parse_hex(&c)),
                        uptime_secs: created.filter(|c| *c <= t).map(|c| (t - c) / 1000),
                        ..Default::default()
                    },
                );
            }
            ("Application Hang", 1002) => {
                let app = get("AppName", 0).map(|a| file_name(&a)).unwrap_or_default();
                add(
                    app,
                    AppFault {
                        at_ms: t,
                        kind: Some(FaultKind::Hang),
                        version: get("AppVersion", 1),
                        ..Default::default()
                    },
                );
            }
            (".NET Runtime", 1026) => {
                // One text: "Application: Foo.exe\nFramework Version: …\n
                // Description: …\nException Info: System.IO.FileNotFoundException: …"
                let text = v.join("\n");
                let line = |key: &str| {
                    text.lines()
                        .find_map(|l| l.trim().strip_prefix(key).map(|r| r.trim().to_owned()))
                };
                let (Some(app), Some(info)) = (line("Application:"), line("Exception Info:"))
                else {
                    continue;
                };
                let kind = info
                    .split([':', ' '])
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if !kind.is_empty() {
                    dotnet.push((file_name(&app), t, kind));
                }
            }
            ("SideBySide", 33 | 35 | 59) => {
                let text = unescape(&v.join(" "));
                let Some(app) = token_ending(&text, ".exe") else {
                    continue;
                };
                let missing = text
                    .split("Dependent Assembly ")
                    .nth(1)
                    .and_then(|r| r.split([',', ' ']).next())
                    .map(str::to_owned)
                    .or_else(|| token_ending(&text, ".dll"));
                add(
                    app,
                    AppFault {
                        at_ms: t,
                        kind: Some(FaultKind::StartFailure),
                        missing,
                        ..Default::default()
                    },
                );
            }
            ("Application Popup", 26) => {
                // "Foo.exe - System Error" / "The code execution cannot proceed
                // because VCRUNTIME140.dll was not found…" (in Windows' language).
                let caption = v.first().cloned().unwrap_or_default();
                let message = v.get(1).cloned().unwrap_or_default();
                let Some(app) = token_ending(&caption, ".exe") else {
                    continue;
                };
                let missing = token_ending(&message, ".dll");
                let code = message
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .find(|w| w.to_lowercase().starts_with("0xc0"))
                    .and_then(parse_hex);
                if missing.is_none() && code.is_none() {
                    continue;
                }
                add(
                    app,
                    AppFault {
                        at_ms: t,
                        kind: Some(FaultKind::StartFailure),
                        missing,
                        code,
                        ..Default::default()
                    },
                );
            }
            _ => {}
        }
    }

    // A .NET error goes with the crash it caused; alone, it is a crash too.
    for (app, t, kind) in dotnet {
        let faults = &mut by_app
            .entry(app.to_lowercase())
            .or_insert_with(|| (app.clone(), Vec::new()))
            .1;
        match faults
            .iter_mut()
            .filter(|f| f.kind() == FaultKind::Crash && f.at_ms.abs_diff(t) <= SAME_CRASH_MS)
            .min_by_key(|f| f.at_ms.abs_diff(t))
        {
            Some(f) => f.dotnet = Some(kind),
            None => faults.push(AppFault {
                at_ms: t,
                kind: Some(FaultKind::Crash),
                code: Some(0xE043_4352),
                dotnet: Some(kind),
                ..Default::default()
            }),
        }
    }

    let mut apps: Vec<AppCrash> = by_app
        .into_values()
        .map(|(app, mut faults)| {
            faults.sort_by_key(|f| std::cmp::Reverse(f.at_ms));
            let count = |k: FaultKind| faults.iter().filter(|f| f.kind() == k).count() as u32;
            let mut modules: HashMap<&str, u32> = HashMap::new();
            for m in faults.iter().filter_map(|f| f.module.as_deref()) {
                *modules.entry(m).or_default() += 1;
            }
            let module = modules
                .into_iter()
                .max_by(|x, y| x.1.cmp(&y.1).then_with(|| y.0.cmp(x.0)))
                .map(|(m, _)| m.to_owned());
            AppCrash {
                app,
                crashes: count(FaultKind::Crash),
                hangs: count(FaultKind::Hang),
                start_failures: count(FaultKind::StartFailure),
                module,
                last_ms: faults.first().map(|f| f.at_ms).unwrap_or(0),
                faults,
            }
        })
        .collect();
    apps.sort_by(|a, b| {
        b.faults
            .len()
            .cmp(&a.faults.len())
            .then(b.last_ms.cmp(&a.last_ms))
    });
    apps
}

// ---------- Exception codes and modules ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AppCause {
    /// A bug in the app itself.
    App,
    /// An add-in, plug-in or extension loaded into the app.
    AddIn,
    /// The graphics driver.
    Graphics,
    /// A security product hooking into the app.
    Security,
    /// A missing or damaged component (runtime, DLL).
    Missing,
    /// Memory ran out.
    Memory,
    /// Files couldn't be read (disk, network drive).
    Disk,
}

impl AppCause {
    pub fn label(self) -> &'static str {
        match self {
            AppCause::App => tr!("The app itself", "L'application elle-même"),
            AppCause::AddIn => tr!("An add-in", "Un module complémentaire"),
            AppCause::Graphics => tr!("Graphics driver", "Pilote graphique"),
            AppCause::Security => tr!("Security software", "Logiciel de sécurité"),
            AppCause::Missing => tr!("Missing component", "Composant manquant"),
            AppCause::Memory => tr!("Memory", "Mémoire"),
            AppCause::Disk => tr!("Disk or network", "Disque ou réseau"),
        }
    }

    fn english(self) -> &'static str {
        match self {
            AppCause::App => "a bug in the app itself",
            AppCause::AddIn => "an add-in, plug-in or third-party module loaded into the app",
            AppCause::Graphics => "the graphics driver",
            AppCause::Security => "security software hooking into the app",
            AppCause::Missing => "a missing or damaged component (runtime, DLL)",
            AppCause::Memory => "memory running out",
            AppCause::Disk => "files that could not be read (disk or network drive)",
        }
    }
}

pub struct ExceptionCode {
    pub code: u32,
    pub name: &'static str,
    pub causes: &'static [AppCause],
    pub en: &'static str,
    pub fr: &'static str,
}

const CODES: &[ExceptionCode] = &[
    ExceptionCode { code: 0xC000_0005, name: "ACCESS_VIOLATION", causes: &[AppCause::App, AppCause::AddIn],
        en: "It read or wrote memory it wasn't allowed to: a bug, or a module loaded into it.",
        fr: "Elle a lu ou écrit une mémoire interdite : un bug, ou un module chargé dans l'application." },
    ExceptionCode { code: 0xC000_0409, name: "STACK_BUFFER_OVERRUN (fail fast)", causes: &[AppCause::App],
        en: "It stopped itself on purpose after detecting a serious internal error.",
        fr: "Elle s'est arrêtée volontairement après avoir détecté une erreur interne grave." },
    ExceptionCode { code: 0xC000_0374, name: "HEAP_CORRUPTION", causes: &[AppCause::App, AppCause::AddIn],
        en: "Its memory was found damaged: a bug, or a module loaded into it.",
        fr: "Sa mémoire a été trouvée abîmée : un bug, ou un module chargé dans l'application." },
    ExceptionCode { code: 0xC000_00FD, name: "STACK_OVERFLOW", causes: &[AppCause::App],
        en: "It went round in circles until it ran out of room (a bug).",
        fr: "Elle a tourné en rond jusqu'à saturation (un bug)." },
    ExceptionCode { code: 0xE043_4352, name: ".NET exception", causes: &[AppCause::App],
        en: "A .NET error the app didn't handle.",
        fr: "Une erreur .NET que l'application n'a pas gérée." },
    ExceptionCode { code: 0xE06D_7363, name: "C++ exception", causes: &[AppCause::App],
        en: "A C++ error the app didn't handle.",
        fr: "Une erreur C++ que l'application n'a pas gérée." },
    ExceptionCode { code: 0x8000_0003, name: "BREAKPOINT", causes: &[AppCause::App],
        en: "It stopped itself on a fatal error (common in browser-based apps: Chrome, Edge, Teams, VS Code).",
        fr: "Elle s'est arrêtée d'elle-même sur une erreur fatale (courant dans les applications basées sur un navigateur : Chrome, Edge, Teams, VS Code)." },
    ExceptionCode { code: 0x4000_0015, name: "FATAL_APP_EXIT", causes: &[AppCause::App],
        en: "It aborted on an error it couldn't recover from.",
        fr: "Elle a abandonné sur une erreur dont elle ne pouvait pas se remettre." },
    ExceptionCode { code: 0xC000_0006, name: "IN_PAGE_ERROR", causes: &[AppCause::Disk],
        en: "Windows couldn't read part of the app from the disk or the network drive it runs from.",
        fr: "Windows n'a pas pu relire une partie de l'application depuis le disque ou le lecteur réseau d'où elle tourne." },
    ExceptionCode { code: 0xC000_001D, name: "ILLEGAL_INSTRUCTION", causes: &[AppCause::App, AppCause::Missing],
        en: "It used a processor instruction this PC doesn't have, or its files are damaged.",
        fr: "Elle a utilisé une instruction que ce processeur n'a pas, ou ses fichiers sont abîmés." },
    ExceptionCode { code: 0xC000_0135, name: "DLL_NOT_FOUND", causes: &[AppCause::Missing],
        en: "A file it needs (a DLL) is missing.",
        fr: "Un fichier dont elle a besoin (une DLL) est introuvable." },
    ExceptionCode { code: 0xC06D_007E, name: "MODULE_NOT_FOUND", causes: &[AppCause::Missing],
        en: "A file it needs (a DLL) is missing.",
        fr: "Un fichier dont elle a besoin (une DLL) est introuvable." },
    ExceptionCode { code: 0xC000_007B, name: "INVALID_IMAGE_FORMAT", causes: &[AppCause::Missing],
        en: "A component doesn't match (32-bit and 64-bit mixed up, or a damaged runtime).",
        fr: "Un composant ne correspond pas (32 et 64 bits mélangés, ou environnement d'exécution abîmé)." },
    ExceptionCode { code: 0xC000_0142, name: "DLL_INIT_FAILED", causes: &[AppCause::Missing, AppCause::Security],
        en: "A component failed to start with it (often a security product or too many open windows).",
        fr: "Un composant n'a pas pu démarrer avec elle (souvent un logiciel de sécurité, ou trop de fenêtres ouvertes)." },
    ExceptionCode { code: 0xC000_0017, name: "NO_MEMORY", causes: &[AppCause::Memory],
        en: "It ran out of memory.",
        fr: "Elle a manqué de mémoire." },
    ExceptionCode { code: 0xC000_012D, name: "COMMITMENT_LIMIT", causes: &[AppCause::Memory],
        en: "Windows ran out of virtual memory.",
        fr: "Windows a manqué de mémoire virtuelle." },
    ExceptionCode { code: 0xC000_0417, name: "INVALID_CRUNTIME_PARAMETER", causes: &[AppCause::App],
        en: "It called a runtime function the wrong way (a bug).",
        fr: "Elle a mal appelé une fonction de son environnement d'exécution (un bug)." },
];

pub fn exception(code: u32) -> Option<&'static ExceptionCode> {
    CODES.iter().find(|c| c.code == code)
}

/// What a faulting module says about the crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModuleKind {
    /// The app's own code.
    Own,
    /// A Windows or runtime library that only reported an error raised by the app.
    Reporter,
    Graphics,
    Security,
    /// An overlay (game, recording, chat) drawn over the app.
    Overlay,
    /// Anything else loaded into the app: an add-in, a plug-in, a library.
    ThirdParty,
}

const REPORTERS: &[&str] = &[
    "kernelbase.dll",
    "ntdll.dll",
    "kernel32.dll",
    "ucrtbase.dll",
    "msvcrt.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "msvcp140.dll",
    "combase.dll",
    "user32.dll",
    "win32u.dll",
    "clr.dll",
    "coreclr.dll",
    "clrjit.dll",
    "mscorwks.dll",
    "kernel.appcore.dll",
    "msvcp_win.dll",
];
const GRAPHICS: &[&str] = &[
    "nvoglv64.dll",
    "nvoglv32.dll",
    "nvwgf2umx.dll",
    "nvwgf2um.dll",
    "nvd3dumx.dll",
    "nvd3dum.dll",
    "nvcuda64.dll",
    "atio6axx.dll",
    "atioglxx.dll",
    "amdxx64.dll",
    "atidxx64.dll",
    "amdvlk64.dll",
    "ig9icd64.dll",
    "ig11icd64.dll",
    "igxelpicd64.dll",
    "igd10iumd64.dll",
    "igd12umd64.dll",
    "igc64.dll",
    "igdumdim64.dll",
    "d3d11.dll",
    "d3d12core.dll",
    "dxgi.dll",
    "vulkan-1.dll",
    "opengl32.dll",
];
const SECURITY: &[&str] = &[
    "aswhook.dll",
    "umppc",
    "cyinjct.dll",
    "hmpalert.dll",
    "inprocessclient64.dll",
    "sophos",
    "tmumh",
    "mfehcinj.dll",
    "epmpthe.dll",
    "ctiuser.dll",
    "edrhook",
    "bdhkm",
    "atcuf64.dll",
];
const OVERLAYS: &[&str] = &[
    "rtsshooks64.dll",
    "discordhook64.dll",
    "gameoverlayrenderer64.dll",
    "graphics-hook64.dll",
    "nvspcap64.dll",
    "overlay64.dll",
    "fraps64.dll",
];

pub fn module_kind(module: &str, own: bool) -> ModuleKind {
    let m = module.to_lowercase();
    let has = |list: &[&str]| {
        list.iter()
            .any(|x| m == *x || (!x.ends_with(".dll") && m.starts_with(x)))
    };
    if has(SECURITY) {
        ModuleKind::Security
    } else if has(GRAPHICS) {
        ModuleKind::Graphics
    } else if has(OVERLAYS) {
        ModuleKind::Overlay
    } else if has(REPORTERS) {
        ModuleKind::Reporter
    } else if own {
        ModuleKind::Own
    } else {
        ModuleKind::ThirdParty
    }
}

fn module_meaning(kind: ModuleKind) -> &'static str {
    match kind {
        ModuleKind::Own => tr!("the app's own code", "le code de l'application elle-même"),
        ModuleKind::Reporter => tr!(
            "a part of Windows that only reported an error raised by the app",
            "une partie de Windows qui n'a fait que signaler une erreur de l'application"
        ),
        ModuleKind::Graphics => tr!("the graphics driver", "le pilote graphique"),
        ModuleKind::Security => tr!(
            "a security product that hooks into the app",
            "un logiciel de sécurité qui s'insère dans l'application"
        ),
        ModuleKind::Overlay => tr!(
            "an overlay drawn over the app (game, recording or chat tool)",
            "une surcouche dessinée sur l'application (outil de jeu, d'enregistrement ou de discussion)"
        ),
        ModuleKind::ThirdParty => tr!(
            "a module from another publisher loaded into the app (an add-in, a plug-in)",
            "un module d'un autre éditeur chargé dans l'application (un module complémentaire, une extension)"
        ),
    }
}

fn module_english(kind: ModuleKind) -> &'static str {
    match kind {
        ModuleKind::Own => "the app's own module",
        ModuleKind::Reporter => "Windows/runtime library that only reports the error",
        ModuleKind::Graphics => "graphics driver",
        ModuleKind::Security => "security product hook",
        ModuleKind::Overlay => "overlay",
        ModuleKind::ThirdParty => "third-party module (add-in, plug-in, library)",
    }
}

/// Common .NET exceptions, in plain words.
fn dotnet_meaning(kind: &str) -> Option<(&'static str, AppCause)> {
    let short = kind.rsplit('.').next().unwrap_or(kind);
    Some(match short {
        "FileNotFoundException" | "DirectoryNotFoundException" => (
            tr!(
                "a file or folder it needs is missing",
                "un fichier ou un dossier dont elle a besoin est introuvable"
            ),
            AppCause::Missing,
        ),
        "DllNotFoundException"
        | "BadImageFormatException"
        | "TypeLoadException"
        | "MissingMethodException" => (
            tr!(
                "one of its components is missing or doesn't match",
                "un de ses composants manque ou ne correspond pas"
            ),
            AppCause::Missing,
        ),
        "OutOfMemoryException" | "InsufficientMemoryException" => (
            tr!("it ran out of memory", "elle a manqué de mémoire"),
            AppCause::Memory,
        ),
        "UnauthorizedAccessException" | "SecurityException" => (
            tr!(
                "it was refused access to a file, a folder or a setting",
                "l'accès à un fichier, un dossier ou un réglage lui a été refusé"
            ),
            AppCause::App,
        ),
        "IOException" => (
            tr!(
                "reading or writing a file failed",
                "la lecture ou l'écriture d'un fichier a échoué"
            ),
            AppCause::Disk,
        ),
        "NullReferenceException"
        | "InvalidOperationException"
        | "ArgumentException"
        | "ArgumentNullException"
        | "IndexOutOfRangeException"
        | "InvalidCastException"
        | "KeyNotFoundException" => (
            tr!("a programming error", "une erreur de programmation"),
            AppCause::App,
        ),
        "TypeInitializationException" | "ConfigurationErrorsException" | "XamlParseException" => (
            tr!(
                "it failed to start up (often its configuration)",
                "elle n'a pas réussi à démarrer (souvent sa configuration)"
            ),
            AppCause::App,
        ),
        _ => return None,
    })
}

// ---------- Reading ----------

/// An app read in plain language.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppView {
    pub crash: AppCrash,
    /// Display name ("Microsoft Teams").
    pub name: String,
    /// Most likely first.
    pub causes: Vec<AppCause>,
    /// One or two sentences: what happens.
    pub explanation: String,
    /// "Fails in KERNELBASE.dll (…): …".
    pub module_line: Option<String>,
    /// "0xC0000409 STACK_BUFFER_OVERRUN: …".
    pub code_line: Option<String>,
    pub dotnet_line: Option<String>,
    /// Regularities: after an update, at startup, memory full, versions.
    pub patterns: Vec<String>,
    pub advice: Vec<String>,
    /// English, for the AI.
    pub patterns_en: Vec<String>,
}

/// A module that made several apps crash: a common culprit.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedModule {
    pub module: String,
    pub kind: ModuleKind,
    pub apps: Vec<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppsReport {
    pub apps: Vec<AppView>,
    pub shared: Vec<SharedModule>,
    pub headline: String,
    pub summary: String,
    /// 0 none, 1 a few, 2 an app keeps crashing.
    pub level: u8,
}

/// A software change Vigil recorded for an app (an update): when, and what.
pub type Change = (u64, String);

fn display_name(exe: &str) -> String {
    crate::catalog::lookup(exe)
        .map(|k| k.display_name().to_owned())
        .unwrap_or_else(|| crate::catalog::fallback_name(exe))
}

fn plural(n: usize, en1: &str, enn: &str, fr1: &str, frn: &str) -> String {
    let word = if n > 1 { tr!(enn, frn) } else { tr!(en1, fr1) };
    format!("{n} {word}")
}

fn figures(a: &AppCrash) -> String {
    let mut parts = Vec::new();
    if a.crashes > 0 {
        parts.push(plural(
            a.crashes as usize,
            "crash",
            "crashes",
            "plantage",
            "plantages",
        ));
    }
    if a.hangs > 0 {
        parts.push(plural(
            a.hangs as usize,
            "freeze",
            "freezes",
            "blocage",
            "blocages",
        ));
    }
    if a.start_failures > 0 {
        parts.push(plural(
            a.start_failures as usize,
            "failed start",
            "failed starts",
            "démarrage raté",
            "démarrages ratés",
        ));
    }
    parts.join(", ")
}

/// Reads every app. `load_before` gives what Vigil measured before a moment;
/// `updates` the changes Vigil recorded for an app (by display name); `when`
/// words a moment ("yesterday 14:02").
pub fn assess(
    apps: &[AppCrash],
    load_before: &dyn Fn(u64) -> Option<LoadBefore>,
    updates: &dyn Fn(&str, &str) -> Vec<Change>,
    when: &dyn Fn(u64) -> String,
) -> AppsReport {
    let views: Vec<AppView> = apps
        .iter()
        .map(|a| read_app(a, load_before, updates, when))
        .collect();

    // Modules (not Windows' reporters, not the apps' own) that several apps
    // crashed in.
    let mut by_module: HashMap<String, (ModuleKind, Vec<String>)> = HashMap::new();
    for v in &views {
        let mut seen = Vec::new();
        for f in &v.crash.faults {
            let Some(m) = &f.module else { continue };
            let kind = module_kind(m, f.own_module);
            if matches!(kind, ModuleKind::Reporter | ModuleKind::Own) || seen.contains(m) {
                continue;
            }
            seen.push(m.clone());
            by_module
                .entry(m.to_lowercase())
                .or_insert_with(|| (kind, Vec::new()))
                .1
                .push(v.name.clone());
        }
    }
    let mut shared: Vec<SharedModule> = by_module
        .into_iter()
        .filter(|(_, (_, apps))| apps.len() >= 2)
        .map(|(module, (kind, apps))| {
            let module = views
                .iter()
                .flat_map(|v| v.crash.faults.iter())
                .filter_map(|f| f.module.clone())
                .find(|m| m.to_lowercase() == module)
                .unwrap_or(module);
            let list = apps.join(", ");
            let text = tr!(
                format!("{module} made {} apps crash ({list}): it is {}, the likely common cause.", apps.len(), module_meaning(kind)),
                format!("{module} a fait planter {} applications ({list}) : c'est {}, la cause commune probable.", apps.len(), module_meaning(kind))
            );
            SharedModule { module, kind, apps, text }
        })
        .collect();
    shared.sort_by(|a, b| {
        b.apps
            .len()
            .cmp(&a.apps.len())
            .then(a.module.cmp(&b.module))
    });

    let total: usize = views.iter().map(|v| v.crash.faults.len()).sum();
    let worst = views
        .iter()
        .map(|v| v.crash.faults.len())
        .max()
        .unwrap_or(0);
    let level = if total == 0 {
        0
    } else if worst >= 3 || !shared.is_empty() {
        2
    } else {
        1
    };
    let headline = match views.first() {
        None => tr!(
            "No app crashed in the last 30 days",
            "Aucune application n'a planté ces 30 derniers jours"
        )
        .to_owned(),
        Some(top) => {
            let apps = plural(views.len(), "app", "apps", "application", "applications");
            tr!(
                format!("{apps} had trouble in 30 days — mostly {}", top.name),
                format!(
                    "{apps} ont eu des soucis en 30 jours — surtout {}",
                    top.name
                )
            )
        }
    };
    let summary = if total == 0 {
        tr!(
            "No crash, freeze or failed start recorded by Windows.",
            "Aucun plantage, blocage ni démarrage raté enregistré par Windows."
        )
        .to_owned()
    } else {
        let shared_part = match shared.first() {
            Some(s) => tr!(
                format!(" One module is behind several of them: {}.", s.module),
                format!(
                    " Un même module est en cause dans plusieurs : {}.",
                    s.module
                )
            ),
            None => String::new(),
        };
        tr!(
            format!("{} recorded by Windows.{shared_part} For each app: what failed, what it means, and what to try.", plural(total, "problem", "problems", "problème", "problèmes")),
            format!("{} enregistrés par Windows.{shared_part} Pour chaque application : ce qui a échoué, ce que ça veut dire, et quoi essayer.", plural(total, "problème", "problèmes", "problème", "problèmes"))
        )
    };
    AppsReport {
        apps: views,
        shared,
        headline,
        summary,
        level,
    }
}

fn read_app(
    a: &AppCrash,
    load_before: &dyn Fn(u64) -> Option<LoadBefore>,
    updates: &dyn Fn(&str, &str) -> Vec<Change>,
    when: &dyn Fn(u64) -> String,
) -> AppView {
    let name = display_name(&a.app);
    let mut score: HashMap<AppCause, u32> = HashMap::new();
    let mut add = |c: AppCause, w: u32| *score.entry(c).or_default() += w;

    let crashes: Vec<&AppFault> = a
        .faults
        .iter()
        .filter(|f| f.kind() == FaultKind::Crash)
        .collect();
    let mut memory_full = 0;
    for f in &a.faults {
        match f.kind() {
            FaultKind::StartFailure => add(AppCause::Missing, 5),
            FaultKind::Hang => {
                add(AppCause::App, 1);
                add(AppCause::Disk, 1);
            }
            FaultKind::Crash => {
                let kind = f.module.as_deref().map(|m| module_kind(m, f.own_module));
                match kind {
                    Some(ModuleKind::Graphics) => add(AppCause::Graphics, 4),
                    Some(ModuleKind::Security) => add(AppCause::Security, 4),
                    Some(ModuleKind::Overlay) | Some(ModuleKind::ThirdParty) => {
                        add(AppCause::AddIn, 3)
                    }
                    Some(ModuleKind::Own) => add(AppCause::App, 3),
                    Some(ModuleKind::Reporter) | None => {}
                }
                if let Some(c) = f.code.and_then(exception) {
                    for (i, cause) in c.causes.iter().enumerate() {
                        add(*cause, if i == 0 { 2 } else { 1 });
                    }
                }
                if let Some((_, cause)) = f.dotnet.as_deref().and_then(dotnet_meaning) {
                    add(cause, 2);
                }
            }
        }
        if let Some(l) = load_before(f.at_ms) {
            if l.memory_max >= 95.0 || l.commit_max.is_some_and(|k| k >= 95.0) {
                memory_full += 1;
                add(AppCause::Memory, 3);
            }
        }
    }
    let mut causes: Vec<(AppCause, u32)> = score.into_iter().collect();
    causes.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
    let causes: Vec<AppCause> = causes.into_iter().take(2).map(|c| c.0).collect();

    // The most frequent module and code among the crashes.
    let most = |values: Vec<String>| -> Option<(String, usize)> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for v in values {
            *counts.entry(v).or_default() += 1;
        }
        counts
            .into_iter()
            .max_by(|x, y| x.1.cmp(&y.1).then_with(|| y.0.cmp(&x.0)))
    };
    let module = most(crashes.iter().filter_map(|f| f.module.clone()).collect());
    let module_line = module.as_ref().map(|(m, n)| {
        let own = crashes
            .iter()
            .any(|f| f.module.as_deref() == Some(m) && f.own_module);
        let kind = module_kind(m, own);
        let times = if *n > 1 {
            tr!(format!(" ({n} times)"), format!(" ({n} fois)"))
        } else {
            String::new()
        };
        tr!(
            format!("Fails in {m}{times}: {}.", module_meaning(kind)),
            format!("Échoue dans {m}{times} : {}.", module_meaning(kind))
        )
    });
    let code = most(
        crashes
            .iter()
            .filter_map(|f| f.code)
            .map(|c| format!("{c:08X}"))
            .collect(),
    )
    .and_then(|(c, _)| u32::from_str_radix(&c, 16).ok());
    let code_line = code.map(|c| match exception(c) {
        Some(e) => format!("0x{c:08X} {} — {}", e.name, tr!(e.en, e.fr)),
        None => format!(
            "0x{c:08X} — {}",
            tr!(
                "a less common error code; the AI assistant can look it up.",
                "un code d'erreur moins courant ; l'assistant IA peut le rechercher."
            )
        ),
    });
    let dotnet = most(a.faults.iter().filter_map(|f| f.dotnet.clone()).collect());
    let dotnet_line = dotnet.as_ref().map(|(t, _)| match dotnet_meaning(t) {
        Some((meaning, _)) => tr!(
            format!(".NET error {t}: {meaning}."),
            format!("Erreur .NET {t} : {meaning}.")
        ),
        None => tr!(format!(".NET error {t}."), format!("Erreur .NET {t}.")),
    });
    let missing = most(a.faults.iter().filter_map(|f| f.missing.clone()).collect());

    // Regularities.
    let mut patterns = Vec::new();
    let mut patterns_en = Vec::new();
    let first = a.faults.iter().map(|f| f.at_ms).min().unwrap_or(0);
    let changes = updates(&name, &a.app);
    if let Some((at, what)) = changes
        .iter()
        .filter(|(at, _)| *at <= first)
        .max_by_key(|(at, _)| *at)
    {
        if first.saturating_sub(*at) <= 14 * DAY_MS && a.faults.len() >= 2 {
            patterns.push(tr!(
                format!(
                    "Every problem came after this change: {what} ({}).",
                    when(*at)
                ),
                format!(
                    "Tous les problèmes sont arrivés après ce changement : {what} ({}).",
                    when(*at)
                )
            ));
            patterns_en.push(format!(
                "all of them after a change recorded by Vigil: \"{what}\""
            ));
        }
    }
    let at_start = crashes
        .iter()
        .filter(|f| f.uptime_secs.is_some_and(|u| u <= STARTUP_SECS))
        .count();
    if at_start >= 2 || (at_start == 1 && crashes.len() == 1) {
        let n = crashes.len();
        patterns.push(match (n, at_start) {
            (1, _) => tr!(
                "It crashed right at startup.".to_owned(),
                "Elle a planté dès le démarrage.".to_owned()
            ),
            (_, 1) => tr!(
                format!("1 of {n} crashes happened right at startup."),
                format!("1 plantage sur {n} est arrivé dès le démarrage.")
            ),
            _ => tr!(
                format!("{at_start} of {n} crashes happened right at startup."),
                format!("{at_start} plantages sur {n} sont arrivés dès le démarrage.")
            ),
        });
        patterns_en.push(format!(
            "{at_start} of {} crashes within {STARTUP_SECS} s of the app starting",
            crashes.len()
        ));
    }
    if memory_full > 0 {
        patterns.push(tr!(
            format!(
                "Memory was nearly full {memory_full} of {} times.",
                a.faults.len()
            ),
            format!(
                "La mémoire était presque pleine {memory_full} fois sur {}.",
                a.faults.len()
            )
        ));
        patterns_en.push(format!(
            "memory nearly full (Vigil's measurements) at {memory_full} of {} problems",
            a.faults.len()
        ));
    }
    let mut versions: Vec<&str> = a
        .faults
        .iter()
        .filter_map(|f| f.version.as_deref())
        .collect();
    versions.sort();
    versions.dedup();
    match versions.as_slice() {
        [] => {}
        [v] if a.faults.len() >= 2 => {
            patterns.push(tr!(
                format!("All on version {v}."),
                format!("Toujours en version {v}.")
            ));
            patterns_en.push(format!("all on version {v}"));
        }
        [_] => {}
        many => {
            let list = many.join(", ");
            patterns.push(tr!(
                format!("On several versions: {list}."),
                format!("Sur plusieurs versions : {list}.")
            ));
            patterns_en.push(format!("on several versions: {list}"));
        }
    }

    // What it means, in a sentence.
    let explanation = match (causes.first(), &missing) {
        (_, Some((m, _))) if a.start_failures > 0 => tr!(
            format!("{name} couldn't start because {m} is missing or damaged."),
            format!("{name} n'a pas pu démarrer car {m} est manquant ou abîmé.")
        ),
        (Some(AppCause::Graphics), _) => tr!(
            format!("{name} crashes inside the graphics driver: the driver is the first suspect, not the app."),
            format!("{name} plante dans le pilote graphique : c'est lui le premier suspect, pas l'application.")
        ),
        (Some(AppCause::Security), _) => tr!(
            format!("{name} crashes inside a security product that hooks into it."),
            format!("{name} plante dans un logiciel de sécurité qui s'insère dans l'application.")
        ),
        (Some(AppCause::AddIn), _) => tr!(
            format!("{name} crashes in a module that isn't its own: most likely an add-in or a plug-in."),
            format!("{name} plante dans un module qui n'est pas le sien : très probablement un module complémentaire ou une extension.")
        ),
        (Some(AppCause::Memory), _) => tr!(
            format!("{name} crashes when memory runs out."),
            format!("{name} plante quand la mémoire vient à manquer.")
        ),
        (Some(AppCause::Disk), _) if a.hangs > 0 && a.crashes == 0 => tr!(
            format!("{name} freezes: it waits for something that doesn't answer (a network drive, a server, a disk)."),
            format!("{name} se fige : elle attend quelque chose qui ne répond pas (un lecteur réseau, un serveur, un disque).")
        ),
        (Some(AppCause::Disk), _) => tr!(
            format!("{name} couldn't read its own files (disk or network drive)."),
            format!("{name} n'a pas pu relire ses propres fichiers (disque ou lecteur réseau).")
        ),
        (Some(AppCause::Missing), _) => tr!(
            format!("{name} lacks a component it needs."),
            format!("Il manque à {name} un composant dont elle a besoin.")
        ),
        _ => tr!(
            format!("{name} fails on its own: most likely a bug in this version."),
            format!("{name} échoue d'elle-même : très probablement un bug de cette version.")
        ),
    };

    let module_name = module.as_ref().map(|(m, _)| m.as_str()).unwrap_or("");
    let advice: Vec<String> = causes
        .iter()
        .map(|c| match c {
            AppCause::App => tr!(
                format!("Update {name} (Updates page). If it keeps failing, reinstall it, or report it to its publisher or IT with the dates."),
                format!("Mettez à jour {name} (page Mises à jour). Si ça continue, réinstallez-la, ou signalez-le à l'éditeur ou au service informatique avec les dates.")
            ),
            AppCause::AddIn => tr!(
                format!("Disable or update the add-in {module_name} (in Office: File › Options › Add-ins), then try again."),
                format!("Désactivez ou mettez à jour le module {module_name} (dans Office : Fichier › Options › Compléments), puis réessayez.")
            ),
            AppCause::Graphics => tr!(
                "Update the graphics driver; in the app, turn off hardware acceleration if it offers it.".to_owned(),
                "Mettez à jour le pilote graphique ; dans l'application, désactivez l'accélération matérielle si elle le propose.".to_owned()
            ),
            AppCause::Security => tr!(
                format!("Tell IT: the security product ({module_name}) may need an update or an exception for {name}."),
                format!("Prévenez le service informatique : le logiciel de sécurité ({module_name}) a peut-être besoin d'une mise à jour ou d'une exception pour {name}.")
            ),
            AppCause::Missing => match &missing {
                Some((m, _)) => tr!(
                    format!("Repair or reinstall {name}. {m} usually comes with a Microsoft runtime (Visual C++ Redistributable, .NET): installing it again often fixes it."),
                    format!("Réparez ou réinstallez {name}. {m} vient en général d'un environnement Microsoft (Visual C++ Redistributable, .NET) : le réinstaller règle souvent le problème.")
                ),
                None => tr!(
                    format!("Repair or reinstall {name}: a file or a runtime it needs (Visual C++ Redistributable, .NET) may be missing or damaged."),
                    format!("Réparez ou réinstallez {name} : un fichier ou un environnement dont elle a besoin (Visual C++ Redistributable, .NET) manque peut-être ou est abîmé.")
                ),
            },
            AppCause::Memory => tr!(
                "Close heavy apps before using it (Memory page), or ask IT about more RAM.".to_owned(),
                "Fermez les applications gourmandes avant de l'utiliser (page Mémoire), ou demandez plus de mémoire au service informatique.".to_owned()
            ),
            AppCause::Disk => tr!(
                format!("Check the network drives and servers {name} uses, and the disk's health (System info)."),
                format!("Vérifiez les lecteurs réseau et serveurs qu'utilise {name}, et la santé du disque (Infos système).")
            ),
        })
        .collect();

    AppView {
        crash: a.clone(),
        name,
        causes,
        explanation,
        module_line,
        code_line,
        dotnet_line,
        patterns,
        advice,
        patterns_en,
    }
}

/// The figures of an app, in the current language ("3 crashes, 1 freeze").
pub fn app_figures(a: &AppCrash) -> String {
    figures(a)
}

/// The apps' part of the AI dossier, in English, nothing identifying.
pub fn dossier_lines(report: &AppsReport, days: u64, local: &dyn Fn(u64) -> String) -> Vec<String> {
    let mut out = vec![format!(
        "App crashes, freezes and failed starts over the last {days} days (Application log), most affected first:"
    )];
    if report.apps.is_empty() {
        out.push("- none".into());
    }
    for v in report.apps.iter().take(10) {
        let a = &v.crash;
        out.push(format!(
            "- {} ({}): {} crash(es), {} freeze(s), {} failed start(s); latest {}",
            v.name,
            a.app,
            a.crashes,
            a.hangs,
            a.start_failures,
            local(a.last_ms)
        ));
        for f in a.faults.iter().take(6) {
            let mut parts = vec![format!("{} {:?}", local(f.at_ms), f.kind()).to_lowercase()];
            if let Some(ver) = &f.version {
                parts.push(format!("version {ver}"));
            }
            if let Some(m) = &f.module {
                parts.push(format!(
                    "faulting module {m}{} ({})",
                    f.module_version
                        .as_ref()
                        .map(|v| format!(" {v}"))
                        .unwrap_or_default(),
                    module_english(module_kind(m, f.own_module))
                ));
            }
            if let Some(c) = f.code {
                parts.push(format!(
                    "exception 0x{c:08X}{}",
                    exception(c)
                        .map(|e| format!(" {}", e.name))
                        .unwrap_or_default()
                ));
            }
            if let Some(t) = &f.dotnet {
                parts.push(format!(".NET {t}"));
            }
            if let Some(u) = f.uptime_secs {
                parts.push(format!("after {u} s running"));
            }
            if let Some(m) = &f.missing {
                parts.push(format!("missing {m}"));
            }
            out.push(format!("   - {}", parts.join("; ")));
        }
        if a.faults.len() > 6 {
            out.push(format!("   - …and {} more", a.faults.len() - 6));
        }
        if !v.patterns_en.is_empty() {
            out.push(format!("   Patterns: {}", v.patterns_en.join("; ")));
        }
        if !v.causes.is_empty() {
            out.push(format!(
                "   Vigil's first reading: {}",
                v.causes
                    .iter()
                    .map(|c| c.english())
                    .collect::<Vec<_>>()
                    .join(", then ")
            ));
        }
    }
    for s in &report.shared {
        out.push(format!(
            "Shared module: {} ({}) is the faulting module in {} apps: {}",
            s.module,
            module_english(s.kind),
            s.apps.len(),
            s.apps.join(", ")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_are_told_apart() {
        assert_eq!(module_kind("KERNELBASE.dll", false), ModuleKind::Reporter);
        assert_eq!(module_kind("nvoglv64.dll", false), ModuleKind::Graphics);
        assert_eq!(module_kind("umppc17305.dll", false), ModuleKind::Security);
        assert_eq!(module_kind("RTSSHooks64.dll", false), ModuleKind::Overlay);
        assert_eq!(module_kind("Teams.dll", true), ModuleKind::Own);
        assert_eq!(
            module_kind("SignatureAddin64.dll", false),
            ModuleKind::ThirdParty
        );
    }

    #[test]
    fn filetimes_and_tokens() {
        // 2025-11-18 00:00:00 UTC.
        assert_eq!(filetime_ms("0x01DC581E48540000"), Some(1_763_424_000_000));
        assert_eq!(
            token_ending(
                "The code execution cannot proceed because VCRUNTIME140.dll was not found.",
                ".dll"
            ),
            Some("VCRUNTIME140.dll".into())
        );
        assert_eq!(
            token_ending("Tool.exe - System Error", ".exe"),
            Some("Tool.exe".into())
        );
        assert_eq!(parse_hex("c0000409"), Some(0xC000_0409));
    }
}
