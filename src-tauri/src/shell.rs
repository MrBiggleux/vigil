//! Brings the taskbar back when an installer closed Explorer and didn't
//! restart it (see vigil_core::shell for why that happens).

use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::AppHandle;
use vigil_core::journal::EventLevel;
use vigil_core::shell::{self, Action, Watchdog};
use vigil_core::tr;

const TICK: Duration = Duration::from_secs(3);
/// An install Vigil ran this recently is the likely cause.
const INSTALL_WINDOW_MS: u64 = 3 * 60_000;
/// Time Explorer gets to build the taskbar after being started.
const SETTLE: Duration = Duration::from_secs(8);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

pub fn start_watcher(app: &AppHandle) {
    // Nothing to watch where there is no taskbar to find (not Windows).
    if shell::taskbar_present().is_none() {
        return;
    }
    let app = app.clone();
    let _ = thread::Builder::new()
        .name("vigil-shell".into())
        .spawn(move || {
            let mut watchdog = Watchdog::default();
            loop {
                thread::sleep(TICK);
                let present = shell::taskbar_present().unwrap_or(true);
                let cause = crate::software::recent_install(INSTALL_WINDOW_MS);
                match watchdog.observe(now_ms(), present, cause.is_some()) {
                    Action::Nothing => {}
                    Action::Restart { missing_for_ms } => {
                        restart(&app, missing_for_ms, cause.as_deref())
                    }
                    Action::GiveUp => give_up(&app),
                }
            }
        });
}

fn restart(app: &AppHandle, missing_for_ms: u64, cause: Option<&str>) {
    let outcome = shell::restart_explorer();
    thread::sleep(SETTLE);
    let back = shell::taskbar_present().unwrap_or(false);
    let secs = (missing_for_ms / 1000).max(1);
    let why = match cause {
        Some(name) => tr!(
            format!("Explorer had stopped, most likely during the update of {name}: its installer closes Explorer to replace a file it uses and, run silently, didn't start it again."),
            format!("Explorer s'était arrêté, très probablement pendant la mise à jour de {name} : son programme d'installation ferme Explorer pour remplacer un fichier qu'il utilise et, lancé en silencieux, ne l'a pas relancé.")
        ),
        None => tr!(
            "Explorer had stopped without starting again (an installer or a crash).".to_owned(),
            "Explorer s'était arrêté sans redémarrer (un programme d'installation ou un plantage).".to_owned()
        ),
    };
    if back {
        let closed = if outcome.closed > 0 {
            tr!(
                if outcome.closed == 1 {
                    " A stuck Explorer process was closed first; open folder windows closed with it.".to_owned()
                } else {
                    format!(" {} stuck Explorer processes were closed first; open folder windows closed with them.", outcome.closed)
                },
                format!(" Vigil a d'abord fermé les processus Explorer restés bloqués ({}) ; les fenêtres de dossiers ouvertes ont été fermées avec eux.", outcome.closed)
            )
        } else {
            String::new()
        };
        crate::activity::record_action(
            app,
            EventLevel::Success,
            tr!("Taskbar restored", "Barre des tâches rétablie"),
            tr!(
                format!("{why}\n\nThe taskbar and Start menu were missing for {secs} s; Vigil restarted Explorer.{closed}"),
                format!("{why}\n\nLa barre des tâches et le menu Démarrer avaient disparu depuis {secs} s ; Vigil a relancé Explorer.{closed}")
            ),
        );
    } else if outcome.refused > 0 {
        crate::activity::record_action(
            app,
            EventLevel::Warning,
            tr!("Taskbar still missing", "La barre des tâches n'est pas revenue"),
            tr!(
                format!("{why}\n\nAn Explorer process started with administrator rights blocks the restart, and Vigil isn't allowed to close it. {}", by_hand_en()),
                format!("{why}\n\nUn processus Explorer lancé avec des droits administrateur bloque la relance, et Vigil n'a pas le droit de le fermer. {}", by_hand_fr())
            ),
        );
    }
    // Otherwise the watchdog tries again in a minute, then gives up with advice.
}

fn give_up(app: &AppHandle) {
    crate::activity::record_action(
        app,
        EventLevel::Warning,
        tr!(
            "Taskbar still missing",
            "La barre des tâches n'est pas revenue"
        ),
        tr!(
            format!(
                "Vigil restarted Explorer several times without getting the taskbar back. {}",
                by_hand_en()
            ),
            format!(
                "Vigil a relancé Explorer plusieurs fois sans retrouver la barre des tâches. {}",
                by_hand_fr()
            )
        ),
    );
}

fn by_hand_en() -> &'static str {
    "To restore it: Ctrl+Shift+Esc opens Task Manager; end every \"Windows Explorer\" task, then File › Run new task › explorer.exe (without \"Create this task with administrative privileges\")."
}

fn by_hand_fr() -> &'static str {
    "Pour la retrouver : Ctrl+Maj+Échap ouvre le Gestionnaire des tâches ; terminez chaque tâche « Explorateur Windows », puis Fichier › Exécuter une nouvelle tâche › explorer.exe (sans cocher « Créer cette tâche avec des privilèges d'administration »)."
}
