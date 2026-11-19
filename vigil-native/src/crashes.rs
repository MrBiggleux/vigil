//! The Crashes page: blue screens, sudden stops and forced shutdowns read from
//! Windows' event logs (vigil-app `crashes`), each with what Windows wrote
//! just before, the likely causes, and the AI assistant to investigate.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use vigil_app::crashes as app_crashes;
use vigil_app::Ctx;
use vigil_core::crashes::{ClueKind, CrashReport, Facts, IncidentKind, Verdict};
use vigil_core::tr;

use crate::fmt::{bytes, relative, when};
use crate::mock;
use crate::{AppCrashRow, AppWindow, CrashClue, CrashPage, CrashRow, CrashSuspect};

/// The logs are read again when the page opens after this long.
const STALE_MS: u64 = 10 * 60_000;

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> Option<R> {
    PAGE.with(|p| p.borrow_mut().as_mut().map(f))
}

fn ss(s: impl Into<SharedString>) -> SharedString {
    s.into()
}

fn list<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

struct Page {
    ctx: Ctx,
    ui: slint::Weak<AppWindow>,
    facts: Option<Arc<Facts>>,
    report: Option<CrashReport>,
    /// The AI's dossier, built with the report.
    dossier: String,
    busy: bool,
    read_at: u64,
    lang_fr: bool,
}

pub fn install(ctx: Ctx, ui: &AppWindow) {
    PAGE.with(|p| {
        *p.borrow_mut() = Some(Page {
            ctx,
            ui: ui.as_weak(),
            facts: None,
            report: None,
            dossier: String::new(),
            busy: false,
            read_at: 0,
            lang_fr: vigil_core::i18n::is_fr(),
        })
    });
    let page = ui.global::<CrashPage>();
    page.on_refresh(|| {
        with(|p| p.load(true));
    });
    page.on_investigate({
        let ui = ui.as_weak();
        move || {
            if let Some(ui) = ui.upgrade() {
                with(|p| p.publish());
                crate::assistant::ask(&ui, "crashes", "", "");
            }
        }
    });
    page.on_ask({
        let ui = ui.as_weak();
        move |i| {
            let Some(ui) = ui.upgrade() else { return };
            let question = with(|p| {
                p.publish();
                p.question(i as usize)
            })
            .flatten();
            if let Some(q) = question {
                crate::assistant::ask(&ui, "crashes", "", &q);
            }
        }
    });
}

/// The page was opened.
pub fn open() {
    with(|p| {
        let fr = vigil_core::i18n::is_fr();
        if fr != p.lang_fr {
            p.lang_fr = fr;
            p.report = None;
        }
        if p.busy {
            return;
        }
        if p.facts.is_none() || now_ms().saturating_sub(p.read_at) > STALE_MS {
            p.load(false);
        } else if p.report.is_none() {
            p.assess();
        } else {
            p.render();
        }
    });
}

/// vigil-app read the logs (at startup, or for another page).
pub fn on_crashes() {
    with(|p| {
        if mock::enabled() || p.busy {
            return;
        }
        if let Some((facts, at)) = app_crashes::cached(&p.ctx) {
            if p.facts.as_ref().is_none_or(|f| !Arc::ptr_eq(f, &facts)) {
                p.facts = Some(facts);
                p.read_at = at;
                p.report = None;
                if p.ui.upgrade().is_some_and(|ui| ui.get_view() == "crashes") {
                    p.assess();
                }
            }
        }
    });
}

pub fn relabel(ui: &AppWindow) {
    with(|p| {
        p.lang_fr = vigil_core::i18n::is_fr();
        p.report = None;
        if ui.get_view() == "crashes" && p.facts.is_some() {
            p.assess();
        }
    });
}

/// The dossier for a newly opened assistant window.
pub fn publish_context() {
    with(|p| p.publish());
}

impl Page {
    fn load(&mut self, refresh: bool) {
        self.busy = true;
        self.render();
        if mock::enabled() {
            let delay = if refresh { 900 } else { 400 };
            slint::Timer::single_shot(Duration::from_millis(delay), || {
                with(|p| {
                    p.facts = Some(Arc::new(mock::crash_facts()));
                    p.read_at = now_ms();
                    p.assess();
                });
            });
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        let _ = std::thread::Builder::new()
            .name("vigil-crashes-page".into())
            .spawn(move || {
                let facts = app_crashes::facts(&ctx, refresh);
                let read_at = app_crashes::cached(&ctx).map_or_else(now_ms, |c| c.1);
                let _ = ui.upgrade_in_event_loop(move |_| {
                    with(|p| {
                        p.facts = Some(facts);
                        p.read_at = read_at;
                        p.assess();
                    });
                });
            });
    }

    /// Reads the facts in the current language (history files: off the UI thread).
    fn assess(&mut self) {
        let Some(facts) = self.facts.clone() else {
            return;
        };
        self.busy = true;
        if mock::enabled() {
            let report = vigil_core::crashes::assess(&facts, &mock::crash_load, now_ms());
            let dossier = vigil_core::crashes::dossier(
                &report,
                &facts,
                &mock::crash_time,
                &mock::crash_context(),
            );
            self.done(report, dossier);
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        let read_at = self.read_at;
        let _ = std::thread::Builder::new()
            .name("vigil-crashes-assess".into())
            .spawn(move || {
                let report = app_crashes::assess(&ctx, &facts, read_at);
                let dossier = app_crashes::dossier(&ctx, &report, &facts);
                let _ = ui.upgrade_in_event_loop(move |_| {
                    with(|p| p.done(report, dossier));
                });
            });
    }

    fn done(&mut self, report: CrashReport, dossier: String) {
        self.busy = false;
        self.report = Some(report);
        self.dossier = dossier;
        self.publish();
        self.render();
    }

    /// The dossier goes to the assistant's context (while its window is open).
    fn publish(&self) {
        if self.report.is_none() {
            return;
        }
        let dossier = self.dossier.clone();
        crate::assistant::context("crashes", || serde_json::json!({ "dossier": dossier }));
    }

    /// The question behind "Ask AI about this crash", in the user's language.
    fn question(&self, i: usize) -> Option<String> {
        let r = self.report.as_ref()?;
        let v = r.incidents.get(i)?;
        let at = when(v.incident.at_ms());
        let what = match &v.code {
            Some(code) => format!("{} {code}", v.title.to_lowercase()),
            None => v.title.to_lowercase(),
        };
        Some(tr!(
            format!("Investigate crash #{} ({what}, {at}): what most likely caused it, judging by the events just before and the rest of the data? How sure can we be, and what should I try or tell IT?", i + 1),
            format!("Enquête sur le plantage n°{} ({what}, {at}) : quelle en est la cause la plus probable, d'après les événements juste avant et le reste des données ? Avec quelle certitude, et que dois-je essayer ou dire au service informatique ?", i + 1)
        ))
    }

    fn render(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let page = ui.global::<CrashPage>();
        page.set_busy(self.busy);
        let Some(r) = &self.report else {
            page.set_state(0);
            return;
        };
        if !r.available {
            page.set_state(2);
            page.set_summary(ss(&r.summary));
            return;
        }
        page.set_state(1);
        page.set_verdict(match r.verdict {
            Verdict::Good => 0,
            Verdict::Watch => 1,
            Verdict::Problem => 2,
        });
        page.set_headline(ss(&r.headline));
        page.set_summary(ss(&r.summary));
        page.set_checked(ss(tr!(
            format!("Event logs read {}", relative(r.checked_at_ms)),
            format!("Journaux lus {}", relative(r.checked_at_ms))
        )));
        page.set_suspects(list(
            r.suspects
                .iter()
                .map(|s| CrashSuspect {
                    label: ss(s.cause.label()),
                    score: s.score as f32 / 100.0,
                    why: ss(&s.why),
                })
                .collect(),
        ));
        page.set_incidents(list(r.incidents.iter().map(row).collect()));
        page.set_apps(list(
            r.apps
                .iter()
                .take(8)
                .map(|a| {
                    let mut parts = Vec::new();
                    if a.crashes > 0 {
                        parts.push(tr!(
                            format!(
                                "{} crash{}",
                                a.crashes,
                                if a.crashes > 1 { "es" } else { "" }
                            ),
                            format!(
                                "{} plantage{}",
                                a.crashes,
                                if a.crashes > 1 { "s" } else { "" }
                            )
                        ));
                    }
                    if a.hangs > 0 {
                        parts.push(tr!(
                            format!("{} freeze{}", a.hangs, if a.hangs > 1 { "s" } else { "" }),
                            format!("{} blocage{}", a.hangs, if a.hangs > 1 { "s" } else { "" })
                        ));
                    }
                    AppCrashRow {
                        app: ss(&a.app),
                        figure: ss(parts.join(" · ")),
                        module: ss(a
                            .module
                            .as_ref()
                            .map(|m| tr!(format!("in {m}"), format!("dans {m}")))
                            .unwrap_or_default()),
                        when: ss(relative(a.last_ms)),
                    }
                })
                .collect(),
        ));
        page.set_signs(list(
            r.background
                .iter()
                .filter(|(k, _)| !matches!(k, ClueKind::ServiceCrashed))
                .map(|(k, n)| {
                    ss(if *n > 1 {
                        tr!(
                            format!("{} ({n} times)", k.text()),
                            format!("{} ({n} fois)", k.text())
                        )
                    } else {
                        k.text().to_owned()
                    })
                })
                .collect(),
        ));
    }
}

fn row(v: &vigil_core::crashes::IncidentView) -> CrashRow {
    let i = &v.incident;
    let mut flags = Vec::new();
    if i.last_alive_ms.is_some() {
        flags.push(tr!(
            format!("Windows restarted {}", when(i.logged_ms)),
            format!("Windows a redémarré {}", when(i.logged_ms))
        ));
    }
    if i.during_sleep {
        flags.push(tr!("During sleep or wake-up", "Pendant la veille ou le réveil").to_owned());
    }
    if i.dump {
        flags.push(
            tr!(
                "A memory dump was saved (useful to IT)",
                "Un fichier de vidage mémoire a été enregistré (utile au service informatique)"
            )
            .to_owned(),
        );
    }
    let load = v.load.as_ref().map(|l| {
        let apps = l
            .apps
            .iter()
            .take(3)
            .map(|(a, mb, _)| format!("{a} {}", bytes(mb * 1024 * 1024)))
            .collect::<Vec<_>>()
            .join(", ");
        let commit = l
            .commit_max
            .map(|k| tr!(format!(", virtual memory {k:.0}%"), format!(", mémoire virtuelle {k:.0}\u{a0}%")))
            .unwrap_or_default();
        tr!(
            format!(
                "Vigil was measuring: processor up to {:.0}%, memory up to {:.0}%{commit}.{}",
                l.cpu_max,
                l.memory_max,
                if apps.is_empty() { String::new() } else { format!(" Heaviest: {apps}.") }
            ),
            format!(
                "Vigil mesurait : processeur jusqu'à {:.0}\u{a0}%, mémoire jusqu'à {:.0}\u{a0}%{commit}.{}",
                l.cpu_max,
                l.memory_max,
                if apps.is_empty() { String::new() } else { format!(" Les plus gourmands : {apps}.") }
            )
        )
    });
    CrashRow {
        kind: match i.kind {
            IncidentKind::BlueScreen => 0,
            IncidentKind::SuddenStop => 1,
            IncidentKind::PowerButton => 2,
        },
        title: ss(&v.title),
        when: ss(when(i.at_ms())),
        ago: ss(relative(i.at_ms())),
        code: ss(v.code.clone().unwrap_or_default()),
        meaning: ss(&v.meaning),
        causes: list(v.causes.iter().map(|c| ss(c.label())).collect()),
        flags: ss(flags.join(" · ")),
        clues: list(
            v.clues
                .iter()
                .map(|c| CrashClue {
                    when: ss(when(c.at_ms)),
                    text: ss(c.kind.text()),
                    what: ss(match (&c.what, c.count) {
                        (Some(w), n) if n > 1 => format!("{w} · ×{n}"),
                        (Some(w), _) => w.clone(),
                        (None, n) if n > 1 => format!("×{n}"),
                        _ => String::new(),
                    }),
                    tone: match c.kind {
                        ClueKind::DriverInstalled | ClueKind::UpdateInstalled => 0,
                        ClueKind::HardwareFatal
                        | ClueKind::DiskError
                        | ClueKind::MemoryTestFailed
                        | ClueKind::GraphicsReset => 2,
                        _ => 1,
                    },
                })
                .collect(),
        ),
        load: ss(load.unwrap_or_default()),
    }
}
