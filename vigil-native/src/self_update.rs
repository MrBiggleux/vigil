//! Settings › Updates › Vigil, and the side bar's reminder: Vigil's own
//! updates (vigil-app `self_update`).

use slint::{ComponentHandle, SharedString};
use vigil_app::self_update::{self, Phase, Settings, View};
use vigil_app::Ctx;
use vigil_core::tr;

use crate::{mock, AppWindow, VigilUpdate};

pub fn install(ctx: Ctx, ui: &AppWindow) {
    let page = ui.global::<VigilUpdate>();
    let settings = self_update::settings(&ctx);
    page.set_automatic(settings.automatic);
    page.set_beta(settings.beta);

    page.on_check({
        let (ctx, weak) = (ctx.clone(), ui.as_weak());
        move || {
            if !mock::enabled() {
                self_update::check(&ctx);
            } else if let Some(ui) = weak.upgrade() {
                show(&ui, &mock_view("ready"));
            }
        }
    });
    page.on_install({
        let ctx = ctx.clone();
        move || {
            if !mock::enabled() && self_update::apply(&ctx).is_ok() {
                crate::quit();
            }
        }
    });
    page.on_open_page({
        let ctx = ctx.clone();
        move || {
            if !mock::enabled() {
                let _ = self_update::open_page(&ctx);
            }
        }
    });
    page.on_changed({
        let (ctx, weak) = (ctx.clone(), ui.as_weak());
        move || {
            let Some(ui) = weak.upgrade().filter(|_| !mock::enabled()) else {
                return;
            };
            let page = ui.global::<VigilUpdate>();
            self_update::set_settings(
                &ctx,
                Settings {
                    automatic: page.get_automatic(),
                    beta: page.get_beta(),
                },
            );
        }
    });
    refresh(&ctx, ui);
}

/// After a "self-update" event, or a change of language.
pub fn refresh(ctx: &Ctx, ui: &AppWindow) {
    if mock::enabled() {
        // For screenshots: `VIGIL_UPDATE=ready|download|manual`.
        let state = std::env::var("VIGIL_UPDATE").unwrap_or_default();
        show(ui, &mock_view(&state));
    } else {
        show(ui, &self_update::view(ctx));
    }
}

fn mock_view(state: &str) -> View {
    View {
        phase: match state {
            "ready" => Phase::Ready,
            "download" => Phase::Downloading(62),
            "manual" => Phase::Manual,
            _ => Phase::UpToDate,
        },
        version: Some("1.2.0".into()),
    }
}

fn show(ui: &AppWindow, view: &View) {
    let page = ui.global::<VigilUpdate>();
    let current = self_update::current_version();
    let new = view.version.as_deref().unwrap_or("");
    let installed = tr!(
        format!("Version {current} is installed."),
        format!("La version {current} est installée.")
    );
    let (phase, title, detail) = match &view.phase {
        Phase::Idle => (0, format!("Vigil {current}"), String::new()),
        Phase::Checking => (
            1,
            tr!("Looking for a new version…", "Recherche d'une nouvelle version…").to_owned(),
            installed,
        ),
        Phase::UpToDate => (
            2,
            tr!("Vigil is up to date", "Vigil est à jour").to_owned(),
            installed,
        ),
        Phase::Manual => (
            3,
            tr!(
                format!("Vigil {new} is available"),
                format!("Vigil {new} est disponible")
            ),
            tr!(
                "This copy is updated by hand: download the new version and replace it.",
                "Cette copie se met à jour à la main\u{a0}: téléchargez la nouvelle version et remplacez-la."
            )
            .to_owned(),
        ),
        Phase::Downloading(p) => (
            4,
            tr!(
                format!("Downloading Vigil {new}…"),
                format!("Téléchargement de Vigil {new}…")
            ),
            tr!(format!("{p}%"), format!("{p}\u{202f}%")),
        ),
        Phase::Ready => (
            5,
            format!("Vigil {new}"),
            tr!(
                "Downloaded and verified. Vigil closes for a few seconds, then comes back.",
                "Téléchargé et vérifié. Vigil se ferme quelques secondes, puis revient."
            )
            .to_owned(),
        ),
        Phase::Failed(e) => (
            6,
            tr!("Vigil couldn't be updated", "Vigil n'a pas pu être mis à jour").to_owned(),
            e.clone(),
        ),
    };
    page.set_phase(phase);
    page.set_title(SharedString::from(title));
    page.set_detail(SharedString::from(detail));
    page.set_progress(match view.phase {
        Phase::Downloading(p) => p as f32 / 100.0,
        _ => 0.0,
    });
}
