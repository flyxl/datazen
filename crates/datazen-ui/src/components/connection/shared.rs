//! Port of `packages/frontend/src/components/connection/shared.tsx`.
//!
//! The small helpers the connection dialogs share: a fresh id mint, the colour
//! tag data, and the visible `Label` primitive. React's `Label` is a re-export
//! of `@datazen/ui`; Rune's equivalent lives in `ui::label::Label` and is
//! re-exported here so callers keep the same import surface.

use std::sync::atomic::{AtomicU64, Ordering};

/// Monotonic id source. React mints random `conn_xxxxxxxx` ids; immediate mode
/// needs no cryptography here (ids are local UI keys), so a counter gives stable
/// uniqueness within a process. Removal stage: when a host `newId` port lands.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// React `newId`: an id prefixed `conn_`.
pub fn new_id() -> String {
    let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("conn_{n:08x}")
}

/// React `COLOR_KEYS` — the tag value (hex data) and its exact i18n key.
/// Reuses T103's `COLOR_TAGS` so there is a single definition.
#[allow(unused_imports)] // shared data; consumed by the connection dialogs.
pub use super::connection_advanced_settings::COLOR_TAGS as COLOR_KEYS;

/// React's `Label` re-export from `@datazen/ui`.
#[allow(unused_imports)] // shared primitive; consumed by the connection dialogs.
pub use crate::ui::label::Label;

// Leftover L1 (removal stage): when a Rust `newId` service exists (the host's
// id generator) drop the local counter; when `shared.tsx` is fully ported keep
// these re-exports as the single public surface for the connection dialogs.

/// Connection forms control the open menu. Commit the selection before
/// dismissing it, and dismiss even if the field rejects the received value.
pub(super) fn action_select<S: 'static, A: Clone + 'static, M: Copy + Eq + 'static>(
    select: crate::ui::select::Select,
    open: Option<M>,
    menu: M,
    handler: &Option<std::rc::Rc<dyn Fn(&mut S, A)>>,
    toggle: fn(Option<M>) -> A,
    decode: impl Fn(&str) -> Option<A> + Clone + 'static,
) -> crate::ui::select::Select {
    let on_choose = handler.clone();
    select
        .open(open == Some(menu))
        .on_toggle(crate::ui::bind_action(handler, toggle(Some(menu))))
        .on_close(crate::ui::bind_action(handler, toggle(None)))
        .on_choose(move |state: &mut S, value, _| {
            if let Some(send) = &on_choose {
                if let Some(action) = decode(value) {
                    send(state, action);
                }
                send(state, toggle(None));
            }
        })
}
