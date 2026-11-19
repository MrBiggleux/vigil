//! Vigil's AI assistant window on its own (development). The native app
//! ships it inside its own executable: `vigil-native --assistant`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    vigil_assistant::run(std::env::args().skip(1));
}
