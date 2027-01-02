
use crate::icons::ICON_FILTER;
use crate::ui::prelude::*;

pub const TOGGLE_KEY: &str = "table-filter-toggle";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableFilterToolbarVm {
    pub loading: bool,
    pub filter_panel_open: bool,
    pub applied_filter_count: usize,
    pub draft_filter_count: usize,
}

impl TableFilterToolbarVm {
    pub fn filter_active(&self) -> bool {
        self.filter_panel_open || self.applied_filter_count > 0 || self.draft_filter_count > 0
    }
}

pub(crate) fn manual_toggle<S: 'static>(
    vm: &TableFilterToolbarVm,
    dark: bool,
    action: impl Fn(&mut S) + Clone + 'static,
) -> El {
    let k = kit(dark);
    let toggle = row()
        .key(TOGGLE_KEY)
        .role("button")
        .w(28.0)
        .h(28.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .expanded(vm.filter_panel_open)
        .focusable(!vm.loading)
        .focus_highlight(k.c.hover)
        .help(t("filter.filter"))
        .label(t("filter.filter"))
        .fill(if vm.filter_panel_open {
            k.c.layer_02
        } else {
            k.c.surface_base
        })
        .child(icon(&ICON_FILTER, 14.0).color(if vm.filter_active() {
            k.c.text_accent
        } else {
            k.c.text_muted
        }));
    if vm.loading {
        return toggle.disabled(true);
    }
    crate::ui::dialog::focused_enter(
        toggle.on_press(action.clone()),
        TOGGLE_KEY.into(),
        move |s, _| action(s),
    )
}

#[cfg(test)]
mod tests;
