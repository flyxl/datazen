
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use crate::icons::ICON_PLUS;
use crate::ui::dialog::Dialog;
use crate::ui::select::Select;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DashboardOptionVm {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddToDashboardTarget {
    New { name: String },
    Existing { id: String },
}

#[derive(Clone, Debug, Default)]
pub struct AddToDashboardState {
    pub open: bool,
    pub open_epoch: u64,
    pub request_epoch: u64,
    pub dashboards: Vec<DashboardOptionVm>,
    pub loading: bool,
    pub error: Option<&'static str>,
    pub selection: String,
    pub creating_new: bool,
    pub new_name: TextEdit,
    pub picker_open: bool,
}

impl AddToDashboardState {
    pub fn begin_open(&mut self) {
        self.open = true;
        self.open_epoch = self.open_epoch.saturating_add(1);
        self.request_epoch = self.open_epoch;
        self.loading = true;
        self.error = None;
        self.creating_new = false;
        self.picker_open = false;
        self.new_name = TextEdit::new(t("dashboard.defaultName").to_owned());
    }

    pub fn toggle_picker(&mut self) {
        self.picker_open = !self.picker_open;
    }

    pub fn close_picker(&mut self) {
        self.picker_open = false;
    }

    pub fn deliver_list(&mut self, list: Vec<DashboardOptionVm>, token: u64) -> bool {
        if !self.open || token != self.request_epoch {
            return false;
        }
        self.selection = match list.first() {
            Some(first) => first.id.clone(),
            None => {
                if !self.creating_new {
                    self.creating_new = true;
                    self.new_name.focused = true;
                }
                String::new()
            }
        };
        self.dashboards = list;
        self.loading = false;
        true
    }

    pub fn close(&mut self) {
        self.open = false;
        self.picker_open = false;
    }

    pub fn select(&mut self, id: &str) {
        self.selection = id.to_owned();
        self.picker_open = false;
    }

    pub fn begin_create_new(&mut self) {
        self.creating_new = true;
        self.picker_open = false;
    }

    pub fn begin_create_new_at(&mut self, expected_epoch: u64) -> bool {
        if !self.open
            || self.open_epoch != expected_epoch
            || self.loading
            || self.error.is_some()
            || self.creating_new
        {
            return false;
        }
        self.begin_create_new();
        true
    }

    pub fn back_to_existing(&mut self) {
        if let Some(first) = self.dashboards.first() {
            self.selection = first.id.clone();
            self.creating_new = false;
            self.new_name.focused = false;
        }
    }

    pub fn can_confirm(&self) -> bool {
        !(self.loading
            || self.error.is_some()
            || (self.creating_new && self.new_name.text.trim().is_empty())
            || (!self.creating_new && self.selection.is_empty()))
    }

    pub fn confirm(&self) -> AddToDashboardTarget {
        if self.creating_new {
            let name = self.new_name.text.trim();
            let name = if name.is_empty() {
                t("dashboard.defaultName")
            } else {
                name
            };
            AddToDashboardTarget::New {
                name: name.to_owned(),
            }
        } else {
            AddToDashboardTarget::Existing {
                id: self.selection.clone(),
            }
        }
    }
}

pub struct AddToDashboardDialog<'a, S: 'static> {
    key: &'a str,
    state: &'a AddToDashboardState,
    name_edit: Option<Box<dyn FnOnce(TextField<'a>) -> TextField<'a>>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for AddToDashboardDialog<'_, S> {
        on_close(&mut S);
        on_select(&mut S, String);
        on_begin_new(&mut S, u64) -> bool;
        on_toggle_picker(&mut S);
        on_close_picker(&mut S);
        on_back_existing(&mut S);
        on_confirm(&mut S, AddToDashboardTarget);
    }
}

impl<'a, S: 'static> AddToDashboardDialog<'a, S> {
    pub fn new(key: &'a str, state: &'a AddToDashboardState) -> Self {
        Self {
            key,
            state,
            callbacks: Default::default(),
            name_edit: None,
        }
    }

    pub fn on_edit_name(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.name_edit = Some(Box::new(move |field| field.on_edit(f)));
        self
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.state.open {
            return;
        }
        let mut panel = kit(dark).clone();
        let colors = crate::ui::theme::colors(dark);
        panel.c.bg_base = colors.surface_alt;
        panel.c.bg_icon_button_contrast = colors.accent;
        panel.c.submit_highlight = colors.accent.alpha(0.0);
        let mut dialog = Dialog::new(self.key, t("dashboard.addToDashboard"))
            .open_at(self.state.open_epoch)
            .fit_body(448.0);

        dialog = dialog.footer(self.cancel_button(&panel));
        dialog = dialog.footer(self.confirm_button(&panel));
        let close = self.callbacks.on_close.clone();
        for child in self.body(&panel, dark, layer) {
            dialog = dialog.child(child);
        }

        dialog = dialog.on_close_tx_with_focused_enter(move |s: &mut S, _| {
            if let Some(close) = &close {
                close(s);
            }
        });
        dialog.build(&panel, layer);
    }


    fn cancel_button(&self, k: &Kit) -> El {
        let key = format!("{}-cancel", self.key);
        let button = button::large(t("common.cancel"), ButtonVariant::Ghost);
        if let Some(close) = &self.callbacks.on_close {
            let press = Rc::clone(close);
            let enter = Rc::clone(close);
            return crate::ui::dialog::focused_enter(
                button
                    .on_press(move |s: &mut S| press(s))
                    .build(k)
                    .h(32.0)
                    .key(key.clone()),
                key,
                move |s, _| enter(s),
            );
        }
        button.build(k).h(32.0).key(key)
    }

    fn confirm_button(&self, k: &Kit) -> El {
        const KEY: &str = "add-to-dashboard-confirm";
        let button = button::large(t("common.ok"), ButtonVariant::Submit);
        if let Some(confirm) = self
            .callbacks
            .on_confirm
            .as_ref()
            .filter(|_| self.state.can_confirm())
        {
            let payload = self.state.confirm();
            let submit = {
                let confirm = Rc::clone(confirm);
                move |s: &mut S| confirm(s, payload.clone())
            };
            return crate::ui::dialog::focused_enter(
                button.on_press(submit.clone()).build(k).h(32.0).key(KEY),
                KEY.to_owned(),
                move |s, _| submit(s),
            );
        }
        button.disabled(true).build(k).h(32.0).key(KEY)
    }


    fn body(self, k: &Kit, dark: bool, layer: &mut Vec<El>) -> Vec<El> {
        if let Some(error) = self.state.error {
            return vec![text(t(error))
                .key(format!("{}-error", self.key))
                .role("status")
                .font(type_xs())
                .color(k.c.danger.fg)
                .wrap()];
        }
        if self.state.loading {
            return vec![text(t("common.loading"))
                .key(format!("{}-loading", self.key))
                .font(type_xs())
                .color(k.c.text_muted)];
        }
        if !self.state.creating_new {
            return vec![self.picker_branch(k, layer)];
        }
        vec![self.create_branch(k, dark)]
    }

    fn picker_branch(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let labels = picker_labels(&self.state.dashboards);
        let mut select = Select::from_pairs(
            "dashboard-target-select",
            self.state.dashboards.iter().map(|d| &d.id).zip(labels),
        )
        .selected_or(&self.state.selection, None)
        .placeholder(t("dashboard.selectPanel"))
        .open(self.state.picker_open);
        {
            let toggle = self.callbacks.on_toggle_picker.clone();
            select = select.on_toggle(move |s: &mut S| {
                if let Some(f) = &toggle {
                    f(s);
                }
            });
            let close = self.callbacks.on_close_picker.clone();
            select = select.on_close(move |s: &mut S| {
                if let Some(f) = &close {
                    f(s);
                }
            });
        }
        if let Some(select_cb) = &self.callbacks.on_select {
            let select_cb = Rc::clone(select_cb);
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                select_cb(s, value.to_owned());
            });
        }

        let mut new_link = row().key("dashboard-target-new").gap(4.0).center_y();
        if let Some(begin_new) = &self.callbacks.on_begin_new {
            let begin_new = Rc::clone(begin_new);
            let epoch = self.state.open_epoch;
            let editable = self.name_edit.is_some();
            let activate = move |s: &mut S, tx: &mut Tx| {
                if begin_new(s, epoch) && editable {
                    tx.focus("dashboard-new-panel-name", true);
                }
            };
            new_link = crate::ui::dialog::on_activate(
                new_link
                    .role("button")
                    .label(t("dashboard.createNewPanel"))
                    .focusable(true),
                "dashboard-target-new".to_owned(),
                activate,
            );
        }

        layout::stack("add-to-dashboard-dialog", 8.0)
            .child(k.muted_text(t("dashboard.selectPanel"), type_xs()))
            .child(select.build(k, layer).h(36.0).fill(k.c.surface_float))
            .child(
                new_link
                    .child(icon(&ICON_PLUS, 12.0).color(k.c.text_accent))
                    .child(k.accent_text(t("dashboard.createNewPanel"), type_xs())),
            )
    }

    fn create_branch(self, k: &Kit, dark: bool) -> El {
        let mut field = TextField::standard("dashboard-new-panel-name", &self.state.new_name)
            .placeholder(t("dashboard.name"))
            .height(40.0)
            .pad_x(12.0);
        if let Some(edit) = self.name_edit {
            field = edit(field);
        }
        let field = field
            .build(dark)
            .focus_within_ring(1.0, -1.0, k.c.border_focus);

        let key = format!("{}-select-existing", self.key);
        let mut existing_link = k
            .accent_text(t("dashboard.selectExisting"), type_xs())
            .key(key.clone());
        if let Some(back) = &self.callbacks.on_back_existing {
            let press = Rc::clone(back);
            let enter = Rc::clone(back);
            existing_link = crate::ui::dialog::focused_enter(
                existing_link
                    .role("button")
                    .focusable(true)
                    .on_press(move |s: &mut S| press(s)),
                key,
                move |s, _| enter(s),
            );
        }

        let mut branch = layout::stack("add-to-dashboard-dialog", 8.0)
            .child(
                text(t("dashboard.createNewPanel"))
                    .key(format!("{}-create-new-title", self.key))
                    .font(TextStyle::new(12.0, 500.0))
                    .color(k.c.text_base),
            )
            .child(field);
        branch.push_if(!self.state.dashboards.is_empty(), || existing_link);
        branch
    }
}

fn picker_labels(boards: &[DashboardOptionVm]) -> Vec<String> {
    let mut used = std::collections::HashSet::with_capacity(boards.len());
    boards
        .iter()
        .map(|board| {
            let mut label = board.name.clone();
            if boards
                .iter()
                .filter(|option| option.name == board.name)
                .count()
                > 1
            {
                label = format!("{} · [{}]", board.name, board.id);
            }
            let base = label.clone();
            let mut sequence = 2usize;
            while !used.insert(label.clone()) {
                label = format!("{base} ({sequence})");
                sequence += 1;
            }
            label
        })
        .collect()
}

#[cfg(test)]
mod picker_labels_tests {
    use super::*;
    #[test]
    fn duplicates_and_existing_label_collisions_still_have_distinct_dispatch() {
        let boards = [
            DashboardOptionVm {
                id: "default".into(),
                name: "Board".into(),
            },
            DashboardOptionVm {
                id: "ops".into(),
                name: "Board".into(),
            },
            DashboardOptionVm {
                id: "other".into(),
                name: "Board · [ops]".into(),
            },
        ];
        assert_eq!(
            picker_labels(&boards),
            ["Board · [default]", "Board · [ops]", "Board · [ops] (2)"]
        );
    }
}

fn type_xs() -> TextStyle {
    TextStyle::new(12.0, 400.0)
}
