// Vigil with a native window (Slint): no web view, no IPC. The services
// (vigil-app) run in the same process and the UI reads their state directly.
//
// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assistant;
use bestiaire_slint::chart;
mod controller;
mod crashes;
mod fmt;
mod host;
mod icon;
mod mock;
mod mock_admin;
mod pages;
#[cfg(windows)]
mod paint;
mod platform;
mod prefs;
mod remote;
mod self_update;
mod services;
mod storage;
mod sysinfo;
mod thermal;
mod updates;

use std::cell::RefCell;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use slint::{ComponentHandle, Model};
use vigil_app::{Ctx, ELEVATED_ARG, MINIMIZED_ARG};

slint::include_modules!();

thread_local! {
    #[cfg(windows)]
    static TRAY: RefCell<Option<platform::tray::Tray>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<AppWindow>> = const { RefCell::new(None) };
}

/// Picks the renderer before the window exists. Default: Slint's software
/// renderer, which needs no GPU — the robust choice on virtual machines and
/// remote desktops, and light on memory. `VIGIL_RENDERER=femtovg` uses
/// OpenGL instead; `skia` if Slint was built with it.
fn select_renderer() {
    if std::env::var_os("SLINT_BACKEND").is_some() {
        return; // Slint's own variable wins.
    }
    let renderer = std::env::var("VIGIL_RENDERER").unwrap_or_else(|_| "software".into());
    let backend = match renderer.to_lowercase().as_str() {
        "femtovg" | "gpu" | "opengl" => "winit-femtovg",
        "skia" => "winit-skia",
        "skia-software" => "winit-skia-software",
        _ => "winit-software",
    };
    std::env::set_var("SLINT_BACKEND", backend);
}

pub(crate) fn show_window() {
    WINDOW.with(|w| {
        if let Some(ui) = w.borrow().as_ref() {
            let _ = ui.show();
            ui.window().set_minimized(false);
            set_visible(true);
            repaint_all(ui);
        }
    });
}

/// Repaints the whole window at the next frame (see `repaint-nudge` in app.slint).
fn repaint_all(ui: &AppWindow) {
    ui.set_repaint_nudge(!ui.get_repaint_nudge());
}

/// The window comes back on screen (restored from the taskbar, shown from the
/// tray, focused again): repaint all of it, since Windows may have dropped
/// its pixels meanwhile.
fn repaint_when_back(ui: &AppWindow) {
    use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
    let weak = ui.as_weak();
    #[cfg(windows)]
    let mut subclassed = false;
    ui.window().on_winit_window_event(move |_window, event| {
        // The winit window exists once events arrive: Windows' own repaint
        // requests are caught from then on (paint.rs).
        #[cfg(windows)]
        if !subclassed {
            subclassed = true;
            _window.with_winit_window(|w| paint::install(w, repaint_now));
        }
        let back = match event {
            WindowEvent::Resized(size) => size.width > 0 && size.height > 0,
            WindowEvent::Occluded(occluded) => !occluded,
            WindowEvent::Focused(focused) => *focused,
            _ => false,
        };
        if back {
            if let Some(ui) = weak.upgrade() {
                repaint_all(&ui);
            }
        }
        EventResult::Propagate
    });
}

/// Called from the window procedure (paint.rs), on the UI thread.
#[cfg(windows)]
fn repaint_now() {
    WINDOW.with(|w| {
        if let Ok(w) = w.try_borrow() {
            if let Some(ui) = w.as_ref() {
                repaint_all(ui);
            }
        }
    });
}

fn set_visible(on: bool) {
    with_shared(|s| s.visible.store(on, Ordering::Relaxed));
}

thread_local! {
    static SHARED: RefCell<Option<Arc<host::Shared>>> = const { RefCell::new(None) };
}

fn with_shared(f: impl FnOnce(&host::Shared)) {
    SHARED.with(|s| {
        if let Some(s) = s.borrow().as_ref() {
            f(s)
        }
    });
}

pub(crate) fn set_tray_tooltip(_text: &str) {
    #[cfg(windows)]
    TRAY.with(|t| {
        if let Some(t) = t.borrow().as_ref() {
            t.set_tooltip(_text);
        }
    });
}

pub(crate) fn relabel_tray() {
    #[cfg(windows)]
    TRAY.with(|t| {
        if let Some(t) = t.borrow().as_ref() {
            t.relabel();
        }
    });
}

pub(crate) fn quit() {
    assistant::quit();
    vigil_app::shutdown();
    let _ = slint::quit_event_loop();
}

fn main() -> Result<(), slint::PlatformError> {
    // The AI assistant's window: this same executable, started by Vigil with
    // `--assistant` (see assistant.rs). Nothing of Vigil's own starts then.
    #[cfg(feature = "assistant")]
    if std::env::args().nth(1).as_deref() == Some(assistant::ARG) {
        vigil_assistant::run(std::env::args().skip(2));
        return Ok(());
    }
    let minimized = std::env::args().any(|a| a == MINIMIZED_ARG);
    if std::env::args().any(|a| a == ELEVATED_ARG || a == vigil_app::self_update::UPDATED_ARG) {
        // The copy this one replaces (not elevated, or older) is still
        // closing: let it release the instance port.
        std::thread::sleep(Duration::from_millis(1500));
    }
    platform::log_crashes();
    select_renderer();

    let ui = AppWindow::new()?;
    let weak = ui.as_weak();
    // A second copy asks this one to show its window, then quits.
    let already = platform::single_instance(!minimized, {
        let weak = weak.clone();
        move || {
            let _ = weak.upgrade_in_event_loop(|_| show_window());
        }
    });
    if already {
        return Ok(());
    }

    let shared = Arc::new(host::Shared::default());
    SHARED.with(|s| *s.borrow_mut() = Some(shared.clone()));
    let ctx = Ctx::new(Arc::new(host::NativeHost {
        shared: shared.clone(),
        ui: weak.clone(),
    }));
    vigil_app::start(&ctx);
    controller::install(ctx, &ui);

    repaint_when_back(&ui);
    let has_tray = setup_tray();
    // Closing the window keeps Vigil watching from the tray (where there is one).
    ui.window().on_close_requested(move || {
        if has_tray {
            set_visible(false);
            slint::CloseRequestResponse::HideWindow
        } else {
            quit();
            slint::CloseRequestResponse::HideWindow
        }
    });

    // The services need to know whether anyone is looking (they slow down
    // and stop sending reports otherwise). Slint has no "minimized" event:
    // check every two seconds, which costs nothing measurable.
    let watch = slint::Timer::default();
    watch.start(slint::TimerMode::Repeated, Duration::from_secs(2), {
        let weak = weak.clone();
        let shared = shared.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let w = ui.window();
                let (visible, minimized) = (w.is_visible(), w.is_minimized());
                shared.visible.store(visible, Ordering::Relaxed);
                shared.minimized.store(minimized, Ordering::Relaxed);
                // The pulses (live dot, health orb) stop while nobody looks.
                if ui.get_awake() != (visible && !minimized) {
                    ui.set_awake(visible && !minimized);
                }
            }
        }
    });

    // For screenshots and tests: open on a given page (`VIGIL_VIEW=apps`).
    if let Ok(view) = std::env::var("VIGIL_VIEW") {
        ui.invoke_navigate(view.into());
    }
    // Also for screenshots: `VIGIL_THEME=dark|light` (otherwise the system's),
    // `VIGIL_SIZE=1400x900`, `VIGIL_EXPAND=<app key>` (opens an app in Apps).
    ui.set_still(std::env::var_os("VIGIL_STILL").is_some_and(|v| v != "0"));
    match std::env::var("VIGIL_THEME").as_deref() {
        Ok("dark") => ui.global::<Theme>().set_dark(true),
        Ok("light") => ui.global::<Theme>().set_dark(false),
        _ => {}
    }
    if let Some((w, h)) = std::env::var("VIGIL_SIZE")
        .ok()
        .and_then(|s| {
            s.split_once('x')
                .map(|(w, h)| (w.parse::<f32>(), h.parse::<f32>()))
        })
        .and_then(|(w, h)| Some((w.ok()?, h.ok()?)))
    {
        ui.window().set_size(slint::LogicalSize::new(w, h));
    }
    // `VIGIL_SETTINGS=2` opens Settings on a tab.
    if let Some(tab) = std::env::var("VIGIL_SETTINGS")
        .ok()
        .and_then(|t| t.parse().ok())
    {
        ui.invoke_open_settings(tab);
    }
    // Checks (CI): `VIGIL_ANALYZE=C:\\` analyzes a drive, opens its whole tree
    // and says so on the standard error.
    let analyze_timer = slint::Timer::default();
    if let Ok(path) = std::env::var("VIGIL_ANALYZE") {
        ui.invoke_navigate("storage".into());
        ui.global::<StoragePage>().invoke_analyze(path.into());
        let weak = ui.as_weak();
        let mut opened = false;
        analyze_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_secs(1),
            move || {
                let Some(ui) = weak.upgrade() else { return };
                let page = ui.global::<StoragePage>();
                if page.get_phase() == 2 && !opened {
                    opened = true;
                    page.invoke_expand_all();
                } else if opened {
                    eprintln!("VIGIL_ANALYZE: {} rows", page.get_tree().row_count());
                }
            },
        );
    }
    // Timeline screenshots: `VIGIL_PICK=1` picks the latest slowdown.
    if std::env::var_os("VIGIL_PICK").is_some() {
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_secs(3), move || {
            if let Some(ui) = weak.upgrade() {
                if let Some(e) = ui.get_tl_episodes().row_data(0) {
                    ui.invoke_tl_pick(e.index);
                }
            }
        });
    }
    if let Ok(key) = std::env::var("VIGIL_EXPAND") {
        if !key.is_empty() {
            let weak = ui.as_weak();
            slint::Timer::single_shot(Duration::from_secs(4), move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_expanded(key.as_str().into());
                    ui.invoke_expand(key.into());
                }
            });
        }
    }
    let mock_timer = slint::Timer::default();
    if mock::enabled() {
        let weak = ui.as_weak();
        let feed = move || {
            if let Some(ui) = weak.upgrade() {
                controller::on_report(&ui, mock::report());
            }
        };
        feed();
        mock_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(1500),
            feed,
        );
    }
    WINDOW.with(|w| *w.borrow_mut() = Some(ui.clone_strong()));
    if !(minimized && has_tray) {
        ui.show()?;
        set_visible(true);
    }
    shared.focused.store(true, Ordering::Relaxed);
    slint::run_event_loop_until_quit()?;
    WINDOW.with(|w| *w.borrow_mut() = None);
    Ok(())
}

#[cfg(windows)]
fn setup_tray() -> bool {
    let tray = platform::tray::build(
        || {
            let _ = slint::invoke_from_event_loop(show_window);
        },
        || {
            let _ = slint::invoke_from_event_loop(quit);
        },
    );
    let ok = tray.is_some();
    TRAY.with(|t| *t.borrow_mut() = tray);
    ok
}

#[cfg(not(windows))]
fn setup_tray() -> bool {
    false
}
