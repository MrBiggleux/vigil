// No console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod pane;
mod settings;
mod state;
mod workers;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    // An optional folder can be given on the command line: `glide C:\Projects`.
    let start = std::env::args_os()
        .nth(1)
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(glide_core::places::start_folder);
    state::install(&ui, start);
    ui.run()
}
