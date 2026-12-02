//! Route an operating-system close request to its window's registered owner.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use winit_upstream::{event::WindowEvent, window::WindowId};

type Handler = Rc<dyn Fn()>;

thread_local! {
    static HANDLERS: RefCell<HashMap<WindowId, Handler>> = RefCell::default();
}

/// Register a handler on the window's event-loop thread. Its requests are held
/// until the handler explicitly closes the window or the window is destroyed.
pub fn register(window_id: u64, callback: impl Fn() + 'static) {
    HANDLERS.with(|handlers| {
        handlers
            .borrow_mut()
            .insert(window_id.into(), Rc::new(callback))
    });
}

pub(crate) fn intercept(window_id: WindowId, event: &WindowEvent) -> bool {
    match event {
        WindowEvent::CloseRequested => {
            let handler = HANDLERS.with(|handlers| handlers.borrow().get(&window_id).cloned());
            if let Some(handler) = handler {
                handler();
                return true;
            }
        }
        WindowEvent::Destroyed => {
            HANDLERS.with(|handlers| handlers.borrow_mut().remove(&window_id));
        }
        _ => {}
    }
    false
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) fn clear() {
    HANDLERS.with(|handlers| std::mem::take(&mut *handlers.borrow_mut()));
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn only_close_requests_for_the_registered_window_are_intercepted() {
        let main = WindowId::from(31);
        let child = WindowId::from(32);
        let calls = Rc::new(Cell::new(0));
        let count = Rc::clone(&calls);
        register(main.into(), move || count.set(count.get() + 1));

        assert!(!intercept(child, &WindowEvent::CloseRequested));
        assert!(!intercept(main, &WindowEvent::Focused(false)));
        assert!(intercept(main, &WindowEvent::CloseRequested));
        assert!(intercept(main, &WindowEvent::CloseRequested));
        assert!(!intercept(main, &WindowEvent::Destroyed));
        assert!(!intercept(main, &WindowEvent::CloseRequested));
        assert_eq!(calls.get(), 2);
    }
}
