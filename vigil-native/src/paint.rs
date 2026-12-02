//! Windows: repaint the whole window whenever Windows itself asks for it.
//!
//! Slint's software renderer only redraws what changed since its last frame
//! and copies only that to the window. When Windows drops the window's
//! pixels (long minimized, display asleep, session locked) it sends
//! `WM_PAINT` with the whole window to redraw; Slint, seeing nothing changed,
//! redraws nothing, and the window stays transparent until the mouse hovers
//! something. Repainting when the window comes back (main.rs) wasn't enough:
//! Windows can send that `WM_PAINT` a moment later, after the first frame.
//!
//! So the window procedure is subclassed: a `WM_PAINT` that carries a region
//! (Windows' own, unlike the ones winit asks for with `RDW_INTERNALPAINT`,
//! which carry none) marks the whole window dirty before winit and Slint
//! handle it, so this very frame is complete.

use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::GetUpdateRect;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::WM_PAINT;

const SUBCLASS_ID: usize = 0x5649_4731; // "VIG1"

/// Installs the subclass on the window (once is enough: it lives as long as
/// the window). `repaint` marks the whole window dirty.
pub fn install(window: &Window, repaint: fn()) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return;
    };
    let hwnd = h.hwnd.get() as HWND;
    // SAFETY: the window belongs to this thread (the UI thread), and the
    // callback is a plain function pointer passed as the subclass's data.
    unsafe {
        SetWindowSubclass(hwnd, Some(proc), SUBCLASS_ID, repaint as usize);
    }
}

unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    if msg == WM_PAINT && GetUpdateRect(hwnd, std::ptr::null_mut(), 0) != 0 {
        // SAFETY: `data` is the `fn()` given to `install`.
        let repaint: fn() = std::mem::transmute::<usize, fn()>(data);
        repaint();
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}
