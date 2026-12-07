//! Route macOS close requests into the main window's query guard.

use std::cell::RefCell;
use std::sync::OnceLock;

use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{ffi::object_setClass, msg_send, sel};
use rune::raw_window_handle::RawWindowHandle;
use rune::{App, AppHandle, WindowHandle};

use crate::state_def::AppState;

thread_local! {
    static MAIN_WINDOW: RefCell<Option<AppHandle<AppState>>> = const { RefCell::new(None) };
}

static DELEGATE_CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();

pub(super) fn install(app: App<AppState>) -> App<AppState> {
    let main = app.handle();
    app.on_window(move |window| {
        MAIN_WINDOW.set(Some(main.clone()));
        intercept_close(window);
    })
}

fn intercept_close(window: &WindowHandle) {
    let _ = window.with_raw_handle(|handle| {
        let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
            return;
        };
        // SAFETY: Rune calls this on the UI thread with a live AppKit view.
        // Its window and delegate are borrowed only for this callback.
        unsafe {
            let view: &AnyObject = raw.ns_view.cast().as_ref();
            let window: *mut AnyObject = msg_send![view, window];
            let Some(window) = window.as_ref() else {
                return;
            };
            let delegate: *mut AnyObject = msg_send![window, delegate];
            let Some(original) = delegate.as_ref().map(AnyObject::class) else {
                return;
            };
            let guarded = DELEGATE_CLASS.get_or_init(|| subclass(original));
            if let Some(guarded) = guarded.filter(|class| class.superclass() == Some(original)) {
                // The subclass adds no instance data. All other delegate
                // messages and the original winit state remain inherited.
                object_setClass(delegate, guarded);
            }
        }
    });
}

fn subclass(original: &'static AnyClass) -> Option<&'static AnyClass> {
    let mut class = ClassBuilder::new(c"DataZenRuneMainWindowDelegate", original)?;
    // SAFETY: matches AppKit's BOOL windowShouldClose:(id)sender. This is
    // installed on the main delegate's subclass only.
    unsafe {
        class.add_method(
            sel!(windowShouldClose:),
            request_close as extern "C" fn(*mut AnyObject, Sel, *mut AnyObject) -> Bool,
        );
    }
    Some(class.register())
}

extern "C" fn request_close(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> Bool {
    MAIN_WINDOW.with_borrow(|main| {
        if let Some(main) = main {
            main.update(AppState::request_main_window_close);
        }
    });
    // Rune's Tx closes the window once the query guard permits it.
    Bool::NO
}
