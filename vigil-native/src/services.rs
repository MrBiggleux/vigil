//! The Services page: Windows services with advice, start / stop, how they
//! start, and removal. Every rule is in vigil-core (services.rs,
//! service_removal.rs); this module words what the engine decided and runs
//! its commands off the UI thread.
//!
//! The list is read when the page opens and after each change, never at
//! every report: services don't change on their own often enough to matter.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use vigil_app::services::{self as app_services, ServiceRow};
use vigil_app::{AppState, Ctx};
use vigil_core::identity::SignState;
use vigil_core::service_removal::{Assessment, Backup, Plan};
use vigil_core::services::{Risk, ServiceAction, StartType};
use vigil_core::tr;

use crate::fmt::{bytes, date};
use crate::mock;
use crate::mock_admin;
use crate::{AppWindow, DeletedRow, ServicesPage, SvcRow};

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Page) -> R) -> Option<R> {
    PAGE.with(|p| p.borrow_mut().as_mut().map(f))
}

fn ss(s: impl Into<SharedString>) -> SharedString {
    s.into()
}

/// An action waiting for the confirmation dialog.
enum Pending {
    Control(String, String, ServiceAction),
    Start(String, String, StartType),
}

struct Page {
    ctx: Ctx,
    ui: slint::Weak<AppWindow>,
    all: Vec<ServiceRow>,
    elevated: bool,
    loaded: bool,
    rows: Rc<VecModel<SvcRow>>,
    /// Bumped at each list request: a late answer to an older one is dropped.
    list_req: u64,
    busy: Option<String>,
    messages: HashMap<String, (bool, String)>,
    assessment: Option<Assessment>,
    assess_req: u64,
    pending: Option<Pending>,
    backups: Vec<Backup>,
    backup_busy: Option<String>,
}

pub fn start_label(t: StartType) -> &'static str {
    match t {
        StartType::Automatic => tr!("Automatic", "Automatique"),
        StartType::AutomaticDelayed => tr!("Automatic (delayed)", "Automatique (différé)"),
        StartType::Manual => tr!("Manual", "Manuel"),
        StartType::Disabled => tr!("Disabled", "Désactivé"),
        StartType::System => tr!("System", "Système"),
    }
}

fn start_index(t: StartType) -> i32 {
    match t {
        StartType::Automatic => 0,
        StartType::AutomaticDelayed => 1,
        StartType::Manual => 2,
        StartType::Disabled => 3,
        StartType::System => -1,
    }
}

const SETTABLE: [StartType; 4] = [
    StartType::Automatic,
    StartType::AutomaticDelayed,
    StartType::Manual,
    StartType::Disabled,
];

/// A Windows state ("Running", "Stop Pending"…) in the current language.
fn state_label(state: &str) -> String {
    match state {
        "Running" => tr!("Running", "En cours").into(),
        "Stopped" => tr!("Stopped", "Arrêté").into(),
        "Paused" => tr!("Paused", "En pause").into(),
        "Start Pending" => tr!("Starting", "Démarrage…").into(),
        "Stop Pending" => tr!("Stopping", "Arrêt…").into(),
        "Pause Pending" => tr!("Pausing", "Mise en pause…").into(),
        "Continue Pending" => tr!("Resuming", "Reprise…").into(),
        other => other.into(),
    }
}

fn state_tone(state: &str) -> i32 {
    match state {
        "Running" => 1,
        "Stopped" => 0,
        "Paused" => 2,
        _ => 3,
    }
}

fn risk_index(r: Risk) -> i32 {
    match r {
        Risk::Essential => 0,
        Risk::Careful => 1,
        Risk::Safe => 2,
        Risk::OnDemand => 3,
    }
}

fn risk_label(r: Risk) -> &'static str {
    match r {
        Risk::Essential => tr!("Essential", "Essentiel"),
        Risk::Careful => tr!("Be careful", "Prudence"),
        Risk::Safe => tr!("Safe to change", "Modifiable sans risque"),
        Risk::OnDemand => tr!("Start when needed", "À démarrer au besoin"),
    }
}

fn keep(s: &ServiceRow, filter: i32, q: &str) -> bool {
    let i = &s.info;
    if !q.is_empty()
        && !format!("{} {} {}", i.display_name, i.name, i.description)
            .to_lowercase()
            .contains(q)
    {
        return false;
    }
    match filter {
        1 => i.state == "Running",
        2 => i.state == "Stopped",
        3 => matches!(
            i.start_type,
            StartType::Automatic | StartType::AutomaticDelayed
        ),
        4 => i.third_party,
        5 => {
            i.advice
                .as_ref()
                .is_some_and(|a| matches!(a.risk, Risk::Safe | Risk::OnDemand))
                && i.start_type != StartType::Disabled
        }
        6 => i.orphan,
        _ => true,
    }
}

fn row(s: &ServiceRow) -> SvcRow {
    let i = &s.info;
    SvcRow {
        name: ss(&i.name),
        display: ss(&i.display_name),
        state: ss(state_label(&i.state)),
        tone: state_tone(&i.state),
        start: ss(start_label(i.start_type)),
        start_kind: start_index(i.start_type),
        memory: ss(if s.memory == 0 {
            "—".to_owned()
        } else if i.shared_process {
            format!("{}*", bytes(s.memory))
        } else {
            bytes(s.memory)
        }),
        third: i.third_party,
        orphan: i.orphan,
        risk: i.advice.as_ref().map_or(-1, |a| risk_index(a.risk)),
        risk_label: ss(i.advice.as_ref().map_or("", |a| risk_label(a.risk))),
    }
}

impl Page {
    fn page<'a>(&self, ui: &'a AppWindow) -> ServicesPage<'a> {
        ui.global::<ServicesPage>()
    }

    fn find(&self, name: &str) -> Option<&ServiceRow> {
        self.all.iter().find(|s| s.info.name == name)
    }

    fn open_name(&self, ui: &AppWindow) -> Option<String> {
        let open = self.page(ui).get_open();
        (!open.is_empty()).then(|| open.to_string())
    }

    fn load(&mut self) {
        self.list_req += 1;
        let req = self.list_req;
        if mock::enabled() {
            let (rows, elevated) = mock_admin::services();
            let ui = self.ui.clone();
            // A short delay, like reading the real list.
            slint::Timer::single_shot(std::time::Duration::from_millis(250), move || {
                if let Some(ui) = ui.upgrade() {
                    with(|p| p.loaded(&ui, req, Ok((rows, elevated))));
                }
            });
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let state = ctx.state::<std::sync::Arc<AppState>>();
            let result = app_services::services_list(state)
                .await
                .map(|v| (v.services, v.elevated));
            let _ = ui.upgrade_in_event_loop(move |ui| {
                with(|p| p.loaded(&ui, req, result));
            });
        });
    }

    fn loaded(
        &mut self,
        ui: &AppWindow,
        req: u64,
        result: Result<(Vec<ServiceRow>, bool), String>,
    ) {
        if req != self.list_req {
            return;
        }
        let page = self.page(ui);
        match result {
            Ok((list, elevated)) => {
                self.all = list;
                crate::assistant::context("services", || serde_json::json!(self.all));
                self.elevated = elevated;
                self.loaded = true;
                page.set_error(SharedString::new());
            }
            Err(e) => page.set_error(ss(e)),
        }
        self.backups = self.read_backups();
        self.render(ui);
    }

    fn read_backups(&self) -> Vec<Backup> {
        if mock::enabled() {
            return mock_admin::backups();
        }
        app_services::service_backups(self.ctx.clone()).unwrap_or_default()
    }

    /// The whole page from the current list, filter and search.
    fn render(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        let q = page.get_query().trim().to_lowercase();
        let filter = page.get_filter();
        let rows: Vec<SvcRow> = self
            .all
            .iter()
            .filter(|s| keep(s, filter, &q))
            .map(row)
            .collect();
        crate::pages::sync(&self.rows, rows);
        page.set_loaded(self.loaded);
        page.set_total(self.all.len() as i32);
        page.set_elevated(self.elevated);
        let running = self
            .all
            .iter()
            .filter(|s| s.info.state == "Running")
            .count();
        let third = self.all.iter().filter(|s| s.info.third_party).count();
        let intro = tr!(
            "Programs that run in the background without a window — some from Windows, some installed by other software.",
            "Des programmes qui tournent en arrière-plan, sans fenêtre\u{a0}: certains viennent de Windows, d'autres ont été installés par d'autres logiciels."
        );
        let total = self.all.len();
        page.set_subtitle(ss(if self.loaded {
            tr!(
                format!("{intro} {total} services, {running} running, {third} not from Microsoft."),
                format!(
                    "{intro} {total} service{}, dont {running} en cours d'exécution et {third} hors Microsoft.",
                    if total > 1 { "s" } else { "" }
                )
            )
        } else {
            intro.to_owned()
        }));
        page.set_deleted(ModelRc::new(VecModel::from(
            self.backups
                .iter()
                .map(|b| self.deleted_row(b))
                .collect::<Vec<_>>(),
        )));
        self.detail(ui);
    }

    fn deleted_row(&self, b: &Backup) -> DeletedRow {
        let mut when = tr!(
            format!("Deleted {}", date(b.deleted_ms)),
            format!("Supprimé le {}", date(b.deleted_ms))
        );
        if b.pending_reboot {
            when.push_str(tr!(
                " · Removed at the next restart",
                " · Retiré au prochain redémarrage"
            ));
        }
        let reason = if !b.binary_exists {
            tr!(
                "The program is gone: restoring the service would be pointless.",
                "Le programme n'est plus là\u{202f}: restaurer le service ne servirait à rien."
            )
        } else if !self.elevated {
            tr!(
                "Needs administrator rights.",
                "Exige les droits d'administrateur."
            )
        } else {
            ""
        };
        DeletedRow {
            id: ss(&b.id),
            display: ss(&b.display_name),
            name: ss(&b.name),
            when: ss(when),
            reason: ss(reason),
            busy: self.backup_busy.as_deref() == Some(b.id.as_str()),
        }
    }

    /// "Ask AI about this service": the list goes first, so that the
    /// assistant finds it.
    fn ask_about(&mut self, ui: &AppWindow) {
        let Some(name) = self.open_name(ui) else {
            return;
        };
        if self.loaded {
            crate::assistant::context("services", || serde_json::json!(self.all));
        }
        crate::assistant::ask_service(ui, &name);
    }

    /// The open service's detail.
    fn detail(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        let Some(name) = self.open_name(ui) else {
            return;
        };
        let Some(s) = self.find(&name) else {
            return;
        };
        let i = &s.info;
        page.set_d_risk(i.advice.as_ref().map_or(-1, |a| risk_index(a.risk)));
        page.set_d_advice_summary(ss(i.advice.as_ref().map_or("", |a| a.summary)));
        page.set_d_advice_tip(ss(i.advice.as_ref().map_or("", |a| a.tip)));
        page.set_d_description(ss(&i.description));
        page.set_d_name(ss(&i.name));
        page.set_d_display(ss(&i.display_name));
        page.set_d_account(ss(if i.account.is_empty() {
            "—"
        } else {
            &i.account
        }));
        page.set_d_process(ss(if i.pid > 0 {
            let shared = if i.shared_process {
                tr!(
                    " · shared with other services",
                    " · partagé avec d'autres services"
                )
            } else {
                ""
            };
            format!("PID {}{shared}", i.pid)
        } else {
            tr!("Not running", "Non démarré").to_owned()
        }));
        page.set_d_program(ss(if i.binary_path.is_empty() {
            "—"
        } else {
            &i.binary_path
        }));
        page.set_d_shared_note(i.shared_process && s.memory > 0);
        page.set_d_state(match i.state.as_str() {
            "Running" => 1,
            "Paused" => 2,
            _ => 0,
        });
        page.set_d_can_stop(i.can_stop);
        page.set_d_can_pause(i.can_pause);
        page.set_d_start(start_index(i.start_type));
        page.set_d_busy(self.busy.as_deref() == Some(name.as_str()));
        let (ok, msg) = self
            .messages
            .get(&name)
            .cloned()
            .unwrap_or((true, String::new()));
        page.set_d_message(ss(msg));
        page.set_d_message_ok(ok);
        self.removal(ui);
    }

    /// The "Remove" part, from the engine's assessment.
    fn removal(&self, ui: &AppWindow) {
        let page = self.page(ui);
        let Some(a) = self.assessment.as_ref() else {
            page.set_r_state(0);
            return;
        };
        let start = self.find(&a.name).map(|s| s.info.start_type);
        page.set_r_elevated(a.elevated);
        match a.plan {
            Plan::Refused => {
                page.set_r_state(1);
                page.set_r_text(ss(a.refusal.clone().unwrap_or_default()));
            }
            Plan::Uninstall => {
                let program = a.program.clone().unwrap_or_else(|| a.display_name.clone());
                let publisher = a
                    .publisher
                    .as_ref()
                    .map(|p| format!(" ({p})"))
                    .unwrap_or_default();
                page.set_r_state(3);
                page.set_r_text(ss(tr!(
                    format!("This service belongs to {program}{publisher}. Its own uninstaller removes the service properly, with the program's files."),
                    format!("Ce service appartient à {program}{publisher}. Son propre programme de désinstallation retire le service proprement, avec les fichiers du programme.")
                )));
                page.set_r_button(ss(tr!(
                    format!("Uninstall {program}…"),
                    format!("Désinstaller {program}…")
                )));
                page.set_r_disable_instead(false);
            }
            Plan::Delete => {
                page.set_r_state(2);
                page.set_r_text(ss(if a.orphan {
                    match &a.binary {
                        Some(path) => tr!(
                            format!("Orphan service: its program no longer exists ({path}). Deleting it only removes a dead entry from Windows."),
                            format!("Service orphelin\u{202f}: son programme n'existe plus ({path}). Le supprimer retire seulement une entrée morte de Windows.")
                        ),
                        None => tr!(
                            "Orphan service: it doesn't say which program it runs. Deleting it only removes a dead entry from Windows.",
                            "Service orphelin\u{202f}: il n'indique aucun programme. Le supprimer retire seulement une entrée morte de Windows."
                        )
                        .to_owned(),
                    }
                } else {
                    tr!(
                        "Deleting removes the service from Windows; the program's files stay where they are. Disabling it is reversible and usually enough.",
                        "Supprimer retire le service de Windows\u{202f}; les fichiers du programme restent en place. Le désactiver est réversible et suffit généralement."
                    )
                    .to_owned()
                }));
                page.set_r_button(ss(tr!("Delete the service…", "Supprimer le service…")));
                page.set_r_disable_instead(!a.orphan && start != Some(StartType::Disabled));
            }
        }
    }

    fn assess(&mut self, name: String) {
        self.assess_req += 1;
        let req = self.assess_req;
        self.assessment = None;
        if mock::enabled() {
            let ui = self.ui.clone();
            slint::Timer::single_shot(std::time::Duration::from_millis(350), move || {
                if let Some(ui) = ui.upgrade() {
                    with(|p| {
                        if req == p.assess_req {
                            p.assessment = mock_admin::assess(&name);
                            if p.assessment.is_none() {
                                p.page(&ui).set_r_state(-1);
                            } else {
                                p.removal(&ui);
                            }
                        }
                    });
                }
            });
            return;
        }
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result = app_services::service_removal_info(name).await;
            let _ = ui.upgrade_in_event_loop(move |ui| {
                with(|p| {
                    if req != p.assess_req {
                        return;
                    }
                    match result {
                        Ok(a) => {
                            p.assessment = Some(a);
                            p.removal(&ui);
                        }
                        // Nothing can be said: the part stays hidden.
                        Err(_) => p.page(&ui).set_r_state(-1),
                    }
                });
            });
        });
    }

    fn toggle(&mut self, ui: &AppWindow, name: &str) {
        let page = self.page(ui);
        page.set_open(ss(name));
        if name.is_empty() {
            return;
        }
        page.set_r_state(0);
        self.assess(name.to_owned());
        self.detail(ui);
    }

    /// Runs a change off the UI thread, then reads the list again.
    fn execute(&mut self, ui: &AppWindow, name: String, display: String, op: Pending) {
        self.busy = Some(name.clone());
        self.detail(ui);
        if mock::enabled() {
            let msg = match op {
                Pending::Control(_, _, action) => mock_admin::control(&name, action),
                Pending::Start(_, _, start) => mock_admin::set_start(&name, start),
            };
            let ui = self.ui.clone();
            slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
                if let Some(ui) = ui.upgrade() {
                    with(|p| p.done(&ui, name, Ok(msg)));
                }
            });
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result = match op {
                Pending::Control(_, _, action) => {
                    app_services::service_control(name.clone(), display, action, ctx).await
                }
                Pending::Start(_, _, start) => {
                    app_services::service_set_start(name.clone(), display, start, ctx).await
                }
            };
            let _ = ui.upgrade_in_event_loop(move |ui| {
                with(|p| p.done(&ui, name, result));
            });
        });
    }

    fn done(&mut self, ui: &AppWindow, name: String, result: Result<String, String>) {
        self.busy = None;
        self.messages.insert(
            name,
            match result {
                Ok(m) => (true, m),
                Err(e) => (false, e),
            },
        );
        self.load();
        self.detail(ui);
    }

    fn act(&mut self, ui: &AppWindow, action: &str) {
        let Some(name) = self.open_name(ui) else {
            return;
        };
        let Some(s) = self.find(&name) else { return };
        let display = s.info.display_name.clone();
        let action = match action {
            "start" => ServiceAction::Start,
            "stop" => ServiceAction::Stop,
            "restart" => ServiceAction::Restart,
            "pause" => ServiceAction::Pause,
            _ => ServiceAction::Resume,
        };
        if matches!(action, ServiceAction::Stop | ServiceAction::Restart) {
            let mut detail = String::new();
            if let Some(a) = s.info.advice.as_ref().filter(|a| a.risk == Risk::Careful) {
                detail.push_str(a.tip);
                detail.push(' ');
            }
            if s.info.shared_process {
                detail.push_str(tr!(
                    "It shares a process with other Windows services; only this service is affected.",
                    "Il partage un processus avec d'autres services Windows\u{a0}; seul ce service est concerné."
                ));
            }
            if detail.is_empty() {
                detail = tr!(
                    "Apps relying on it may stop working until it runs again.",
                    "Les applications qui en dépendent risquent de ne plus fonctionner jusqu'à ce qu'il redémarre."
                )
                .into();
            }
            let title = if action == ServiceAction::Stop {
                tr!(
                    format!("Stop “{display}”?"),
                    format!("Arrêter «\u{a0}{display}\u{a0}»\u{202f}?")
                )
            } else {
                tr!(
                    format!("Restart “{display}”?"),
                    format!("Redémarrer «\u{a0}{display}\u{a0}»\u{202f}?")
                )
            };
            self.ask(ui, title, detail, Pending::Control(name, display, action));
        } else {
            self.execute(
                ui,
                name.clone(),
                display.clone(),
                Pending::Control(name, display, action),
            );
        }
    }

    fn set_start(&mut self, ui: &AppWindow, index: i32) {
        let Some(name) = self.open_name(ui) else {
            return;
        };
        let Some(s) = self.find(&name) else { return };
        let Some(&start) = SETTABLE.get(index.max(0) as usize) else {
            return;
        };
        if start == s.info.start_type {
            return;
        }
        let display = s.info.display_name.clone();
        if start == StartType::Disabled {
            let tip = s
                .info
                .advice
                .as_ref()
                .map(|a| a.tip.to_owned())
                .unwrap_or_else(|| {
                    tr!(
                        "You can set it back to Manual at any time.",
                        "Vous pouvez le remettre sur Manuel à tout moment."
                    )
                    .into()
                });
            let title = tr!(
                format!("Disable “{display}”?"),
                format!("Désactiver «\u{a0}{display}\u{a0}»\u{202f}?")
            );
            let detail = tr!(
                format!("It won't be able to start at all, even when something needs it. {tip}"),
                format!(
                    "Il ne pourra plus démarrer du tout, même si quelque chose en a besoin. {tip}"
                )
            );
            self.ask(ui, title, detail, Pending::Start(name, display, start));
        } else {
            self.execute(
                ui,
                name.clone(),
                display.clone(),
                Pending::Start(name, display, start),
            );
        }
    }

    fn ask(&mut self, ui: &AppWindow, title: String, detail: String, pending: Pending) {
        let page = self.page(ui);
        page.set_confirm_title(ss(title));
        page.set_confirm_detail(ss(detail));
        page.set_confirm_open(true);
        self.pending = Some(pending);
    }

    fn confirm(&mut self, ui: &AppWindow) {
        if let Some(p) = self.pending.take() {
            let (name, display) = match &p {
                Pending::Control(n, d, _) | Pending::Start(n, d, _) => (n.clone(), d.clone()),
            };
            self.execute(ui, name, display, p);
        }
    }

    fn cancelled(&mut self, ui: &AppWindow) {
        self.pending = None;
        // The start-type control already moved: put it back.
        self.detail(ui);
    }

    /// Opens the removal dialog for the open service.
    fn open_removal(&self, ui: &AppWindow) {
        let page = self.page(ui);
        let Some(a) = self.assessment.as_ref() else {
            return;
        };
        let Some(s) = self.find(&a.name) else { return };
        let uninstall = a.plan == Plan::Uninstall;
        let program = a
            .program
            .clone()
            .unwrap_or_else(|| s.info.display_name.clone());
        page.set_rm_uninstall(uninstall);
        page.set_rm_title(ss(if uninstall {
            tr!(
                format!("Uninstall {program}?"),
                format!("Désinstaller {program}\u{202f}?")
            )
        } else {
            let d = &s.info.display_name;
            tr!(
                format!("Delete the service “{d}”?"),
                format!("Supprimer le service «\u{a0}{d}\u{a0}»\u{202f}?")
            )
        }));
        page.set_rm_name(ss(&a.name));
        page.set_rm_publisher(ss(a.publisher.clone().unwrap_or_default()));
        page.set_rm_signature(ss(if !a.binary_exists {
            "—".to_owned()
        } else {
            match (a.sign_state, &a.signer) {
                (SignState::Signed, Some(who)) => {
                    tr!(format!("Signed by {who}"), format!("Signé par {who}"))
                }
                (SignState::Unsigned, _) => tr!("Not signed", "Non signé").into(),
                (SignState::Invalid, _) => tr!("Invalid signature", "Signature invalide").into(),
                _ => tr!("Not checked", "Non vérifiée").into(),
            }
        }));
        let running = if a.running {
            tr!(
                "Running: it will be stopped first",
                "En cours\u{202f}: il sera d'abord arrêté"
            )
        } else {
            tr!("Stopped", "Arrêté")
        };
        page.set_rm_state(ss(format!(
            "{running} · {}",
            start_label(s.info.start_type)
        )));
        page.set_rm_program(ss(a.binary.clone().unwrap_or_else(|| "—".into())));
        page.set_rm_missing(!a.binary_exists);
        page.set_rm_description(ss(if a.description.is_empty() {
            &s.info.description
        } else {
            &a.description
        }));
        page.set_rm_safer(!uninstall && !a.orphan && s.info.start_type != StartType::Disabled);
        page.set_rm_consequences(ss(if uninstall {
            tr!(
                format!("Vigil opens the uninstaller of {program}; Windows may ask for administrator consent. Follow its steps: it removes the program, its files and its service."),
                format!("Vigil ouvre le programme de désinstallation de {program}\u{202f}; Windows peut demander l'accord d'un administrateur. Suivez ses étapes\u{202f}: il retire le programme, ses fichiers et son service.")
            )
        } else if a.orphan {
            tr!(
                "Windows forgets this service. Nothing else changes: its program is already gone.",
                "Windows oublie ce service. Rien d'autre ne change\u{202f}: son programme a déjà disparu."
            )
            .into()
        } else {
            tr!(
                "Windows stops and forgets this service. Whatever relies on it stops working; its program stays on the disk. If Windows still holds it, it disappears at the next restart.",
                "Windows arrête puis oublie ce service. Ce qui en dépend cesse de fonctionner\u{202f}; son programme reste sur le disque. Si Windows le tient encore, il disparaîtra au prochain redémarrage."
            )
            .into()
        }));
        page.set_rm_typed_name(ss(if a.typed_confirmation {
            a.name.as_str()
        } else {
            ""
        }));
        page.set_rm_typed(SharedString::new());
        page.set_rm_busy(false);
        page.set_remove_open(true);
    }

    fn remove_confirm(&mut self, ui: &AppWindow) {
        let page = self.page(ui);
        let Some(a) = self.assessment.clone() else {
            return;
        };
        let Some(s) = self.find(&a.name) else { return };
        let (name, display) = (a.name.clone(), s.info.display_name.clone());
        let typed = page.get_rm_typed().to_string();
        page.set_rm_busy(true);
        let uninstall = a.plan == Plan::Uninstall;
        if mock::enabled() {
            let program = a.program.clone().unwrap_or_else(|| display.clone());
            let result: Result<String, String> = Ok(if uninstall {
                tr!(
                    format!("The uninstaller of {program} is open: follow its steps."),
                    format!("Le programme de désinstallation de {program} est ouvert\u{202f}: suivez ses étapes.")
                )
            } else {
                mock_admin::delete(&name)
            });
            let ui = self.ui.clone();
            slint::Timer::single_shot(std::time::Duration::from_millis(900), move || {
                if let Some(ui) = ui.upgrade() {
                    with(|p| p.removed(&ui, name, display, result));
                }
            });
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result = if uninstall {
                app_services::service_uninstall(name.clone(), display.clone(), ctx).await
            } else {
                app_services::service_delete(name.clone(), display.clone(), typed, ctx)
                    .await
                    .map(|d| d.message)
            };
            let _ = ui.upgrade_in_event_loop(move |ui| {
                with(|p| p.removed(&ui, name, display, result));
            });
        });
    }

    fn removed(
        &mut self,
        ui: &AppWindow,
        name: String,
        display: String,
        result: Result<String, String>,
    ) {
        let page = self.page(ui);
        page.set_remove_open(false);
        page.set_rm_busy(false);
        match result {
            Ok(text) => {
                page.set_notice(ss(format!("{display} — {text}")));
                self.messages.insert(name, (true, text));
            }
            Err(e) => {
                self.messages.insert(name, (false, e));
            }
        }
        self.load();
        self.detail(ui);
    }

    fn backup_action(&mut self, id: String, restore: bool) {
        if !restore {
            if mock::enabled() {
                mock_admin::forget(&id);
            } else if let Err(e) = app_services::service_forget_backup(id, self.ctx.clone()) {
                if let Some(ui) = self.ui.upgrade() {
                    self.page(&ui).set_error(ss(e));
                }
            }
            self.load();
            return;
        }
        self.backup_busy = Some(id.clone());
        if let Some(ui) = self.ui.upgrade() {
            self.render(&ui);
        }
        let ui = self.ui.clone();
        let finish = move |result: Result<String, String>| {
            if let Some(ui) = ui.upgrade() {
                with(|p| {
                    p.backup_busy = None;
                    let page = p.page(&ui);
                    match result {
                        Ok(text) => {
                            page.set_error(SharedString::new());
                            page.set_notice(ss(text));
                        }
                        Err(e) => page.set_error(ss(e)),
                    }
                    p.load();
                });
            }
        };
        if mock::enabled() {
            mock_admin::forget(&id);
            let text = tr!(
                "Restored. Restart the PC so Windows loads the service again.",
                "Restauré. Redémarrez le PC pour que Windows recharge le service."
            )
            .to_owned();
            slint::Timer::single_shot(std::time::Duration::from_millis(600), move || {
                finish(Ok(text))
            });
            return;
        }
        let ctx = self.ctx.clone();
        let ui = self.ui.clone();
        vigil_app::rt::runtime().spawn(async move {
            let result = app_services::service_restore(id, ctx).await;
            let _ = ui.upgrade_in_event_loop(move |ui| {
                with(|p| {
                    p.backup_busy = None;
                    let page = p.page(&ui);
                    match result {
                        Ok(text) => {
                            page.set_error(SharedString::new());
                            page.set_notice(ss(text));
                        }
                        Err(e) => page.set_error(ss(e)),
                    }
                    p.load();
                });
            });
        });
    }

    fn relaunch(&mut self, ui: &AppWindow) {
        if mock::enabled() {
            mock_admin::elevate();
            self.load();
            return;
        }
        if let Err(e) = app_services::relaunch_as_admin(self.ctx.clone()) {
            self.page(ui).set_error(ss(e));
        }
    }
}

pub fn install(ctx: Ctx, ui: &AppWindow) {
    let rows = Rc::new(VecModel::default());
    let page = ui.global::<ServicesPage>();
    page.set_rows(ModelRc::from(rows.clone()));
    PAGE.with(|p| {
        *p.borrow_mut() = Some(Page {
            ctx,
            ui: ui.as_weak(),
            all: Vec::new(),
            elevated: true,
            loaded: false,
            rows,
            list_req: 0,
            busy: None,
            messages: HashMap::new(),
            assessment: None,
            assess_req: 0,
            pending: None,
            backups: Vec::new(),
            backup_busy: None,
        })
    });

    // Astuce Slint : each handler gets a weak handle to the window; it is
    // upgraded only while the handler runs, so no reference cycle keeps the
    // window alive.
    let weak = ui.as_weak();
    let on = move |f: fn(&mut Page, &AppWindow)| {
        let weak = weak.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                with(|p| f(p, &ui));
            }
        }
    };
    page.on_query_changed({
        let render = on(|p, ui| p.render(ui));
        move |_| render()
    });
    page.on_filter_changed({
        let render = on(|p, ui| p.render(ui));
        move |_| render()
    });
    page.on_confirm(on(|p, ui| p.confirm(ui)));
    page.on_confirm_cancelled(on(|p, ui| p.cancelled(ui)));
    page.on_remove(on(|p, ui| p.open_removal(ui)));
    page.on_remove_confirm(on(|p, ui| p.remove_confirm(ui)));
    page.on_relaunch(on(|p, ui| p.relaunch(ui)));
    page.on_ask_about(on(|p, ui| p.ask_about(ui)));
    page.on_disable_instead(on(|p, ui| p.set_start(ui, 3)));
    page.on_dismiss_notice({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<ServicesPage>().set_notice(SharedString::new());
            }
        }
    });
    let weak = ui.as_weak();
    page.on_toggle({
        let weak = weak.clone();
        move |name| {
            if let Some(ui) = weak.upgrade() {
                with(|p| p.toggle(&ui, &name));
            }
        }
    });
    page.on_act({
        let weak = weak.clone();
        move |action| {
            if let Some(ui) = weak.upgrade() {
                with(|p| p.act(&ui, &action));
            }
        }
    });
    page.on_set_start({
        let weak = weak.clone();
        move |i| {
            if let Some(ui) = weak.upgrade() {
                with(|p| p.set_start(&ui, i));
            }
        }
    });
    page.on_restore(|id| {
        with(|p| p.backup_action(id.to_string(), true));
    });
    page.on_forget(|id| {
        with(|p| p.backup_action(id.to_string(), false));
    });
}

/// The page was opened: read the services again.
pub fn open() {
    with(|p| p.load());
}

/// The language changed: everything worded in Rust is worded again.
pub fn relabel(ui: &AppWindow) {
    with(|p| {
        if p.loaded {
            // Advice texts come from the engine in the current language.
            p.load();
        }
        p.render(ui);
    });
}

/// The service list for the AI assistant's context (see `assistant::context`).
pub fn publish_context() {
    with(|p| {
        if p.loaded {
            crate::assistant::context("services", || serde_json::json!(p.all));
        }
    });
}
