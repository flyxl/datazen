//! Bind an exclusive set of menus to a single settings draft.
use super::settings_ui::plain_row;
use crate::components::presentation_choices::{select, MenuValue};
use crate::i18n::t;
use crate::ui::button::{self, KeyedButton};
use crate::ui::select::Select;
use rune::{El, TextStyle};
use rune_kit::Kit;
use std::rc::Rc;

pub(super) const TEXT_SM: TextStyle = TextStyle::new(14.0, 400.0);
pub(super) const TEXT_SM_MEDIUM: TextStyle = TextStyle::new(14.0, 500.0);
pub(super) const TEXT_SM_SEMIBOLD: TextStyle = TextStyle::new(14.0, 600.0);

pub(super) struct Menus<'a, S, T, Slot> {
    pub edit: &'a Rc<dyn Fn(&mut S) -> &mut T>,
    pub active: Option<Slot>,
    pub open: fn(&mut T) -> &mut Option<Slot>,
}

impl<S: 'static, T: 'static, Slot: Copy + Eq + 'static> Menus<'_, S, T, Slot> {
    pub fn select<V: MenuValue>(
        &self,
        key: &str,
        slot: Slot,
        current: V,
        apply: fn(&mut T, V),
    ) -> Select {
        let toggle = Rc::clone(self.edit);
        let close = Rc::clone(self.edit);
        let choose = Rc::clone(self.edit);
        let open = self.open;
        select(key, current)
            .open(self.active == Some(slot))
            .on_toggle(move |s: &mut S| {
                let active = open(toggle(s));
                *active = crate::ui::select::toggled_menu(*active, slot);
            })
            .on_close(move |s: &mut S| *open(close(s)) = None)
            .on_choose(move |s: &mut S, value: &str, _tx: &mut rune::Tx| {
                let state = choose(s);
                if let Some(parsed) = V::parse(value) {
                    apply(state, parsed);
                }
                *open(state) = None;
            })
    }
}

/// Scope the popover layer and visual style to a group of settings rows.
pub(super) struct MenuRows<'a, 'm, S, T, Slot> {
    pub kit: &'a Kit,
    pub layer: &'a mut Vec<El>,
    pub menus: Menus<'m, S, T, Slot>,
}

impl<S: 'static, T: 'static, Slot: Copy + Eq + 'static> MenuRows<'_, '_, S, T, Slot> {
    pub fn row<V: MenuValue>(
        &mut self,
        key: &str,
        label: &str,
        slot: Slot,
        current: V,
        apply: fn(&mut T, V),
    ) -> El {
        let field = self
            .menus
            .select(key, slot, current, apply)
            .label(t(label))
            .height(36.0)
            .build(self.kit, self.layer);
        plain_row(self.kit, format!("{key}-row"), t(label), field)
    }
}

/// Validate against the live draft before handing the result to its owner.
pub(super) fn save_button<S: 'static, T: 'static>(
    k: &Kit,
    key: &str,
    label: &str,
    disabled: bool,
    validate: impl Fn(&mut S) -> Option<T> + 'static,
    accept: Option<Rc<dyn Fn(&mut S, T)>>,
) -> El {
    button::extra_large(t(label), rune_kit::ButtonVariant::Submit)
        .disabled(disabled)
        .on_press(move |s: &mut S| {
            if let (Some(value), Some(accept)) = (validate(s), &accept) {
                accept(s, value);
            }
        })
        .build_keyed(&crate::ui::kit::accent_submit(k), key)
}
