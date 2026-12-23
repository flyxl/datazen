//! Port of `packages/frontend/src/windows/dashboard/AddToDashboardDialog.tsx`.
//!
//! The "add to dashboard" modal: pick an existing dashboard from the list the
//! host loads, or switch to creating a new one by name, then confirm.
//!
//! ## What maps where
//!
//! - `dashboardCommands.listDashboards()` is a host concern, not Rune's: the
//!   host calls [`AddToDashboardState::begin_open`] when the `open` prop
//!   turns true, fetches the list out-of-band and delivers it with
//!   [`AddToDashboardState::deliver_list`]. React's `cancelled` flag — set by
//!   the effect's cleanup when the dialog closes or re-opens — is the
//!   `request_epoch` token: a delivery from a superseded request (or after
//!   close) returns `false` and is dropped, exactly as a cancelled promise's
//!   `setState` never lands.
//! - `useLocaleDomains(['dashboard'])` (the web shell's async locale-pack
//!   gate, including its `title="…"` placeholder dialog) has no native
//!   counterpart: the zh-CN table is compiled in by `build.rs`, so the gate
//!   is elided and the dialog never renders half-translated keys.
//! - The five `useState` values (`dashboards`, `loading`, `selection`,
//!   `creatingNew`, `newName`) plus the open flag live in
//!   [`AddToDashboardState`], kept in the owning state `S`. `selection`
//!   stays a `String` where `""` is React's "nothing selected" (the confirm
//!   button's disabled guard reads it exactly that way).
//! - React's `Dashboard` wire type is the host's concern; the dialog needs
//!   only `id` + `name`, so [`DashboardOptionVm`] is the projection (the
//!   host converts, as with `PromptTemplateVm` in the AI settings port).
//! - The OK button's disabled expression — `loading || (creatingNew &&
//!   !newName.trim()) || (!creatingNew && !selection)` — is
//!   [`AddToDashboardState::can_confirm`], and `handleConfirm`'s two
//!   payloads are [`AddToDashboardTarget`] from [`Self::confirm`]: `('new',
//!   trimmed || t('dashboard.defaultName'))` keeps React's fall-back to the
//!   default name for a blank input.
//! - React's `text-accent hover:underline` link buttons (create-new /
//!   select-existing) render as pressable accent text rows: Rune has no
//!   `:hover` pseudo-class, so the underline is a documented delta (the
//!   accent colour and pressability carry the affordance).
//! - The explicit create branch requests the editable name through Tx; an
//!   empty dashboard inventory requests focus on the bound TextEdit itself.
//!
//! ## Keys
//!
//! React `data-testid` values stay verbatim; the rest derive from the
//! component key (default `"add-to-dashboard"`):
//!
//! | part | key |
//! |------|-----|
//! | dialog shell | `<key>`, `<key>-title`, `<key>-close`, `<key>-body`, `<key>-footer`, `<key>-scrim`, `<key>-layer` (from `ui/dialog.rs`) |
//! | body root | `add-to-dashboard-dialog` |
//! | loading line | `<key>-loading` |
//! | target select | `dashboard-target-select` (its trigger key from `ui/select.rs`) |
//! | create-new link | `dashboard-target-new` |
//! | create-new title | `<key>-create-new-title` |
//! | name input | `dashboard-new-panel-name` |
//! | select-existing link | `<key>-select-existing` |
//! | cancel / confirm | `<key>-cancel`, `add-to-dashboard-confirm` |
//!
//! Known deltas (documented, not silent): the panel width is the React
//! panel's `max-w-xl` (432pt) rather than Tailwind's responsive `w-full`; the
//! link buttons lose their hover underline; `Input` maps to the kit
//! `TextField` (the ported-dialog convention); `Plus` is the registry
//! `ICON_PLUS` at 12pt (React `h-3 w-3`).

use std::rc::Rc;

use rune::{col, icon, row, text, El, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::icons::ICON_PLUS;
use crate::ui::dialog::Dialog;
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::select::Select;

/// React's `Dashboard` projection — the dialog reads only `id` and `name`.
#[allow(dead_code)] // reusable port; wired by the dashboard host track
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DashboardOptionVm {
    pub id: String,
    pub name: String,
}

/// The confirm payload: React's `onConfirm(dashboardId | 'new', newName?)`.
#[allow(dead_code)] // reusable port; wired by the dashboard host track
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddToDashboardTarget {
    /// `onConfirm('new', name)` — the name defaults to
    /// `t('dashboard.defaultName')` when blank.
    New { name: String },
    /// `onConfirm(selection)` — an existing dashboard id.
    Existing { id: String },
}

/// Every `useState` of the React component plus the open flag, kept in the
/// owning state `S`.
#[allow(dead_code)] // reusable port; wired by the dashboard host track
#[derive(Clone, Debug, Default)]
pub struct AddToDashboardState {
    /// React's `open` prop; `false` paints nothing at all.
    pub open: bool,
    /// Bumped on each open; the [`Dialog`](crate::ui::dialog::Dialog) reset
    /// token for scroll and focus.
    pub open_epoch: u64,
    /// The load this state waits for; deliveries carrying an older token are
    /// dropped (React's effect-cleanup `cancelled` flag).
    pub request_epoch: u64,
    pub dashboards: Vec<DashboardOptionVm>,
    pub loading: bool,
    /// Stable translation key for a real catalog/bind failure.
    pub error: Option<&'static str>,
    /// React's `selection` (`""` = nothing selected).
    pub selection: String,
    pub creating_new: bool,
    pub new_name: TextEdit,
    /// The picker listbox's open flag. React's `Select` keeps this inside the
    /// component; the kit's `Select` is host-driven, so the dialog state owns
    /// it and the host wires `on_toggle_picker` / `on_close_picker`.
    pub picker_open: bool,
}

#[allow(dead_code)] // reusable port; wired by the dashboard host track
impl AddToDashboardState {
    /// The `open` effect's synchronous half: start loading, leave the
    /// create-new branch, prefill the default name. Stale `dashboards` and
    /// `selection` deliberately survive (React's state does too) until the
    /// delivery overwrites them. The host bumps `request_epoch` here (it
    /// mirrors `open_epoch`) and fetches.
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

    /// The picker trigger's press (React's `Select` opens its listbox).
    pub fn toggle_picker(&mut self) {
        self.picker_open = !self.picker_open;
    }

    /// Outside press / Escape while the listbox is open (React's `Select`
    /// closes itself); choosing an option closes it too.
    pub fn close_picker(&mut self) {
        self.picker_open = false;
    }

    /// The async half: the fetched list lands (React's `.then`) and the
    /// spinner stops (the `finally`). Returns `false` — with the state
    /// untouched — when the token is stale or the dialog closed, which is
    /// React's `cancelled` guard; an applied delivery returns `true`.
    pub fn deliver_list(&mut self, list: Vec<DashboardOptionVm>, token: u64) -> bool {
        if !self.open || token != self.request_epoch {
            return false;
        }
        self.selection = match list.first() {
            Some(first) => first.id.clone(),
            None => {
                // An empty list goes straight to the create-new branch.
                if !self.creating_new {
                    self.creating_new = true;
                    // This may be the first face shown, or it may replace a
                    // loading body while the modal is already mounted. Ask
                    // the bound input, not the decoration around it.
                    self.new_name.focused = true;
                }
                String::new()
            }
        };
        self.dashboards = list;
        self.loading = false;
        true
    }

    /// The `open` prop turning false (header close, Escape, scrim, cancel).
    pub fn close(&mut self) {
        self.open = false;
        self.picker_open = false;
    }

    /// The select's `onChange`.
    pub fn select(&mut self, id: &str) {
        self.selection = id.to_owned();
        self.picker_open = false;
    }

    /// The create-new link (`setCreatingNew(true)`); the name keeps whatever
    /// it holds (React does not reset it here either).
    pub fn begin_create_new(&mut self) {
        self.creating_new = true;
        self.picker_open = false;
    }

    /// Only the current visible picker branch may transition to create.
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

    /// The select-existing link: back to the picker, selection back to the
    /// first dashboard (React `setSelection(dashboards[0]!.id)`).
    pub fn back_to_existing(&mut self) {
        if let Some(first) = self.dashboards.first() {
            self.selection = first.id.clone();
            self.creating_new = false;
            self.new_name.focused = false;
        }
    }

    /// The OK button's `disabled` expression, verbatim:
    /// `loading || (creatingNew && !newName.trim()) || (!creatingNew && !selection)`.
    pub fn can_confirm(&self) -> bool {
        !(self.loading
            || self.error.is_some()
            || (self.creating_new && self.new_name.text.trim().is_empty())
            || (!self.creating_new && self.selection.is_empty()))
    }

    /// `handleConfirm`'s payload: the trimmed name (defaulting to
    /// `t('dashboard.defaultName')` when blank) for the create-new branch,
    /// the selection for the picker branch.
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

#[allow(dead_code)] // reusable port; wired by the dashboard host track
type CloseFn<S> = Rc<dyn Fn(&mut S) + 'static>;
#[allow(dead_code)] // reusable port; wired by the dashboard host track
type ChooseFn<S> = Rc<dyn Fn(&mut S, String) + 'static>;
#[allow(dead_code)] // reusable port; wired by the dashboard host track
type ModeFn<S> = Rc<dyn Fn(&mut S) + 'static>;
#[allow(dead_code)] // reusable port; wired by the dashboard host track
type BeginNewFn<S> = Rc<dyn Fn(&mut S, u64) -> bool + 'static>;

type ConfirmFn<S> = Rc<dyn Fn(&mut S, AddToDashboardTarget) + 'static>;

/// Builder for the dialog, generic over the app state `S` that owns the
/// state (the ported-dialog pattern of `components/connection`).
#[allow(dead_code)] // reusable port; wired by the dashboard host track
pub struct AddToDashboardDialog<'a, S: 'static> {
    key: &'a str,
    state: &'a AddToDashboardState,
    on_close: Option<CloseFn<S>>,
    on_select: Option<ChooseFn<S>>,
    on_begin_new: Option<BeginNewFn<S>>,
    on_back_existing: Option<ModeFn<S>>,
    on_toggle_picker: Option<ModeFn<S>>,
    on_close_picker: Option<ModeFn<S>>,
    on_confirm: Option<ConfirmFn<S>>,
    name_edit: Option<Box<dyn FnOnce(TextField<'a>) -> TextField<'a>>>,
}

#[allow(dead_code)] // reusable port; wired by the dashboard host track
impl<'a, S: 'static> AddToDashboardDialog<'a, S> {
    pub fn new(key: &'a str, state: &'a AddToDashboardState) -> Self {
        Self {
            key,
            state,
            on_close: None,
            on_toggle_picker: None,
            on_close_picker: None,
            on_select: None,
            on_begin_new: None,
            on_back_existing: None,
            on_confirm: None,
            name_edit: None,
        }
    }

    /// Header close / Escape / scrim / footer cancel.
    pub fn on_close(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }

    /// A dashboard picked from the list.
    pub fn on_select(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }

    /// Enter create mode for the expected opening; reporting success moves focus.
    pub fn on_begin_new(mut self, f: impl Fn(&mut S, u64) -> bool + 'static) -> Self {
        self.on_begin_new = Some(Rc::new(f));
        self
    }

    /// The select-existing link.
    /// The picker trigger's press: flip the host's `picker_open`. The kit
    /// `Select` contract requires an enabled select to open; React's `Select`
    /// owns the flag inside the component, the host owns it here.
    pub fn on_toggle_picker(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_toggle_picker = Some(Rc::new(f));
        self
    }

    /// Outside press / Escape closing the listbox.
    pub fn on_close_picker(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close_picker = Some(Rc::new(f));
        self
    }

    pub fn on_back_existing(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_back_existing = Some(Rc::new(f));
        self
    }

    /// The OK action: the only place the confirm payload leaves the dialog.
    /// The payload is computed from the state at build time — the immediate
    /// mode equivalent of React reading the state inside `handleConfirm`.
    pub fn on_confirm(mut self, f: impl Fn(&mut S, AddToDashboardTarget) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(f));
        self
    }

    /// The name input's edit projection into `S` (`React onChange`), the
    /// `TextField::on_edit` convention of `ui/field.rs`.
    pub fn on_edit_name(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.name_edit = Some(Box::new(move |field| field.on_edit(f)));
        self
    }

    /// Paints the modal into `layer`; nothing at all while closed (React's
    /// `Dialog open={false}` renders null).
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
            .open(true)
            .open_epoch(self.state.open_epoch)
            .fit()
            .body_max_height(448.0); // 70vh at the 640pt minimum window

        dialog = dialog.footer(self.cancel_button(&panel));
        dialog = dialog.footer(self.confirm_button(&panel));
        // `on_close` leaves `self` before the consuming `body` call.
        let close = self.on_close.clone();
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

    // ---- footer ---------------------------------------------------------------

    fn cancel_button(&self, k: &Kit) -> El {
        let key = format!("{}-cancel", self.key);
        let button = Button::new(t("common.cancel"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large); // React h-8
        if let Some(close) = &self.on_close {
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
        let button = Button::new(t("common.ok"))
            .variant(ButtonVariant::Submit)
            .control_size(ControlSize::Large);
        if let Some(confirm) = self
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

    // ---- body -----------------------------------------------------------------

    /// The three body branches, exactly one painted (React's `loading` /
    /// `!loading && !creatingNew` / `!loading && creatingNew` guards).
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

    /// The existing-dashboard picker: hint, select, create-new link.
    fn picker_branch(self, k: &Kit, layer: &mut Vec<El>) -> El {
        // The UI kit dispatches by label. A shared name must not dispatch
        // another board's ID. Preserve normal labels and disambiguate only
        // collisions against the entire current label set.
        let labels = picker_labels(&self.state.dashboards);
        let values: Vec<&str> = self
            .state
            .dashboards
            .iter()
            .map(|d| d.id.as_str())
            .collect();
        let current = values
            .iter()
            .position(|id| *id == self.state.selection)
            .map(|index| labels[index].as_str());

        let mut select = Select::new("dashboard-target-select", &labels)
            .values(&values)
            .current(current)
            .placeholder(t("dashboard.selectPanel"))
            .open(self.state.picker_open);
        // The kit's contract: an enabled select must be able to open. The
        // host owns the flag; a host that wires no callback simply keeps the
        // flag where it is (the listbox opens and closes within one frame).
        {
            let toggle = self.on_toggle_picker.clone();
            select = select.on_toggle(move |s: &mut S| {
                if let Some(f) = &toggle {
                    f(s);
                }
            });
            let close = self.on_close_picker.clone();
            select = select.on_close(move |s: &mut S| {
                if let Some(f) = &close {
                    f(s);
                }
            });
        }
        if let Some(select_cb) = &self.on_select {
            let select_cb = Rc::clone(select_cb);
            select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
                select_cb(s, value.to_owned());
            });
        }

        let mut new_link = row().key("dashboard-target-new").gap(4.0).center_y();
        if let Some(begin_new) = &self.on_begin_new {
            let begin_new = Rc::clone(begin_new);
            let epoch = self.state.open_epoch;
            let editable = self.name_edit.is_some();
            let activate = move |s: &mut S, tx: &mut Tx| {
                if begin_new(s, epoch) && editable {
                    tx.focus("dashboard-new-panel-name", true);
                }
            };
            new_link = crate::ui::dialog::focused_enter(
                new_link
                    .role("button")
                    .label(t("dashboard.createNewPanel"))
                    .focusable(true)
                    .on_press_tx(activate.clone()),
                "dashboard-target-new".to_owned(),
                activate,
            );
        }

        col()
            .key("add-to-dashboard-dialog")
            .w_full()
            .gap(8.0) // React space-y-2
            .child(
                text(t("dashboard.selectPanel"))
                    .font(type_xs())
                    .color(k.c.text_muted),
            )
            .child(select.build(k, layer).h(36.0).fill(k.c.surface_float))
            .child(
                new_link
                    .child(icon(&ICON_PLUS, 12.0).color(k.c.text_accent))
                    .child(
                        text(t("dashboard.createNewPanel"))
                            .font(type_xs())
                            .color(k.c.text_accent),
                    ),
            )
    }

    /// The create-new branch: title, name field, select-existing link.
    fn create_branch(self, k: &Kit, dark: bool) -> El {
        let mut field = TextField::new("dashboard-new-panel-name", &self.state.new_name)
            .placeholder(t("dashboard.name"))
            .height(40.0)
            .pad_x(12.0)
            .radius(k.radius.md)
            .fill(k.c.surface_float)
            .border(1.0, k.c.border_base)
            .w_full();
        if let Some(edit) = self.name_edit {
            field = edit(field);
        }
        let field = field
            .build(dark)
            .focus_within_ring(1.0, -1.0, k.c.border_focus);

        let key = format!("{}-select-existing", self.key);
        let mut existing_link = text(t("dashboard.selectExisting"))
            .key(key.clone())
            .font(type_xs())
            .color(k.c.text_accent);
        if let Some(back) = &self.on_back_existing {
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

        let mut branch = col()
            .key("add-to-dashboard-dialog")
            .w_full()
            .gap(8.0) // React space-y-2
            .child(
                text(t("dashboard.createNewPanel"))
                    .key(format!("{}-create-new-title", self.key))
                    .font(TextStyle::new(12.0, 500.0)) // React text-xs font-medium
                    .color(k.c.text_base),
            )
            .child(field);
        // The back-link only exists while at least one dashboard was listed
        // (React `{dashboards.length > 0 && …}`).
        if !self.state.dashboards.is_empty() {
            branch = branch.child(existing_link);
        }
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

/// React's `text-xs` (12px).
fn type_xs() -> TextStyle {
    TextStyle::new(12.0, 400.0)
}
