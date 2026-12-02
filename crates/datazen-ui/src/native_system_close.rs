//! Route the main window's system close event into the running-query guard.

use rune::{raw_window_handle::RawWindowHandle, App};

use crate::state_def::AppState;

pub(super) fn install(app: App<AppState>) -> App<AppState> {
    let main = app.handle();
    app.on_window(move |window| {
        let main = main.clone();
        let _ = window.with_raw_handle(|handle| {
            // Winit 0.30.13 uses the HWND, X11 XID or wl_surface pointer as
            // the corresponding desktop event's WindowId.
            let id = match handle.as_raw() {
                #[cfg(target_os = "windows")]
                RawWindowHandle::Win32(raw) => raw.hwnd.get() as usize as u64,
                #[cfg(target_os = "linux")]
                RawWindowHandle::Xlib(raw) => raw.window as u64,
                #[cfg(target_os = "linux")]
                RawWindowHandle::Xcb(raw) => u64::from(raw.window.get()),
                #[cfg(target_os = "linux")]
                RawWindowHandle::Wayland(raw) => raw.surface.as_ptr() as usize as u64,
                _ => return,
            };
            winit::close_request::register(id, move || {
                main.update(AppState::request_main_window_close);
            });
        });
    })
}
