
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn new_id() -> String {
    let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    format!("conn_{n:08x}")
}

#[allow(unused_imports)]
pub use super::connection_advanced_settings::COLOR_TAGS as COLOR_KEYS;

#[allow(unused_imports)]
pub use crate::ui::label::Label;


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
