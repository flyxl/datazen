//! Port of `packages/frontend/src/windows/dashboard/WidgetEditorDrawer.tsx`
//! (T201).
//!
//! The widget edit drawer: a right-anchored overlay (`fixed inset-0 z-50
//! flex justify-end` — scrim plus a `max-w-md` aside with a left edge rule)
//! the dashboard panel mounts over the grid while a widget is being created
//! or edited. The scrollable body is the form over the widget config — the
//! title, then either the hidden-SQL pair (connection select + the SQL
//! editor) or the workflow source (select or read-only field, plus the
//! open-workflow-editor link), the refresh mode with its preset select and
//! the value/unit interval pair (with the dense-interval warning), the
//! T146 monitor-schedule authorization card for saved interval widgets, the
//! enabled checkbox, the default view mode, the chart type and y-axes when
//! the view is chart, and the alert-rule card — with the save/discard
//! footer. Saving applies React's two guards (a blank title, or a hidden-SQL
//! drawer without a connection or blank SQL) and normalizes the payload
//! (trimmed title, clamped refresh policy).
//!
//! ## What maps where
//!
//! - `useConnectionStore` is a host concern, not Rune's: the open effect's
//!   `void fetchConnections()` becomes the host polling
//!   [`WidgetEditorDrawerState::needs_resync`] (React's `[open, widget,
//!   hiddenSqlProp]` dep array; object identity is value equality here, the
//!   T146/T175 stance — the panel only swaps `editingWidget` when opening),
//!   applying [`WidgetEditorDrawerState::begin_open`], then fetching the
//!   connections out-of-band and delivering them through
//!   [`WidgetEditorDrawerState::deliver_connections`] (token-free, like the
//!   store subscription React reads — a late delivery after close just
//!   updates the list). `crypto.randomUUID()` in `emptyDraft()` is the
//!   host's too ([`begin_open`] takes the fresh id, the T112 ruling).
//! - The three `useState` values (`draft`, `hiddenSql`,
//!   `forceCustomRefresh`) plus the open-time props (`isNew`, `dashboardId`,
//!   the original `widget` / `hiddenSqlProp` the dirty guard compares
//!   against) live in [`WidgetEditorDrawerState`]. The string fields the
//!   React form controls keep `TextEdit` editing surfaces beside the draft
//!   (`title_edit`, `interval_edit`, `y_axes_edit`, `alert_column_edit`,
//!   `threshold_edit`, and the read-only `workflow_readonly_edit`); each
//!   `onChange` is an `apply_*_text` method the host runs from the field's
//!   `on_change` (the kit lands the keystroke first, the T070 coercion
//!   convention).
//! - React's controlled inputs re-derive their display from the draft on
//!   every keystroke — `value={secToUnitAndValue(...).value}`,
//!   `value={yAxes.join(', ')}`, `value={threshold}` — so the round-trip is
//!   part of the behaviour: typing `4` minutes clamps to 120s and re-renders
//!   as `2`, a trailing comma in the y-axes field vanishes, a typed `3.`
//!   threshold normalizes to `3`. The port reproduces this by re-seeding
//!   the `TextEdit` inside the same `apply_*_text` call whenever the
//!   derived text differs (one round converges; `replace_text` parks the
//!   caret at the end, a documented delta for mid-string edits).
//! - `handleSave` is [`WidgetEditorDrawerState::save_payload`]: `None`
//!   while a guard blocks the save (React's early `return`), else the
//!   normalized widget (trimmed title,
//!   [`normalize_refresh_policy`]-clamped refresh) with the alert rule and,
//!   in hidden-SQL mode, the `hiddenSql` pair. The save button stays
//!   pressable while blocked — React's is never `disabled` — but carries no
//!   action, so the press lands nothing (the same observable nothing).
//! - The monitor card's `dirty` prop — `JSON.stringify(draft) !==
//!   JSON.stringify(widget) || JSON.stringify(hiddenSql) !== JSON.stringify(
//!   hiddenSqlProp ?? default)` — is [`WidgetEditorDrawerState::is_dirty`]
//!   (a structural compare; `undefined` alert fields are absent from
//!   React's JSON in both operands, so `None` compares equal to `None`).
//!   Its mount gate `dashboardId && widget && !isNew &&
//!   widget.refresh.mode === 'interval'` reads the **saved** widget's mode,
//!   not the draft's, and is [`Self::monitor_card_pair`].
//! - `MonitorScheduleAuthorization` (T146) mounts with its state nested in
//!   this one (`monitor`); the host runs the card's own
//!   `needs_resync`/`begin_resync`/`deliver_*` cycle against the pair
//!   [`WidgetEditorDrawerState::monitor_card_pair`] returns, and its
//!   authorize/revoke IPC through the drawer's
//!   [`WidgetEditorDrawer::on_monitor_authorize`] /
//!   [`WidgetEditorDrawer::on_monitor_revoke`] slots.
//! - The `SqlEditor` (the CodeMirror engine batch) is a **seam**, the T069
//!   axis-configurator convention: the host builds the editing surface
//!   against the real app state and supplies it through
//!   [`WidgetEditorDrawer::sql_editor`]; the drawer paints it inside
//!   React's `h-40` border box (`data-testid="dashboard-sql-editor"`) and
//!   the host delivers the text back through
//!   [`WidgetEditorDrawerState::set_hidden_sql`]. The `databaseType` prop
//!   the React editor receives is the host's lookup (the drawer never reads
//!   it).
//! - `onClose` / `onSave` / `onOpenWorkflowEditor` are builder callbacks;
//!   every field-level transition (edits, selects, checkboxes) flows through
//!   the single [`state_fn`](WidgetEditorDrawer::state_fn) projection into
//!   the drawer state, the T112 `PanelStateFn` convention — without it the
//!   drawer renders but its presses no-op (the not-yet-wired host's case,
//!   the tile precedent).
//! - The kit `Select` is host-driven like every ported select: the one open
//!   listbox is [`WidgetEditorSelect`] in the state (the workflow-form
//!   convention — React's `ui/Select` keeps its own open state, and closing
//!   on a choice is the choose handler's job, reproduced by every
//!   `set_*` method).
//! - The refresh helpers (`clampRefreshSec`, `normalizeRefreshPolicy`,
//!   `shouldWarnRefreshSec`, `MIN_REFRESH_SEC`,
//!   `REFRESH_WARN_BELOW_SEC`) are the `types/dashboard.ts` runtime
//!   constants, ported here for this drawer; the future `types/dashboard.ts`
//!   logic task rehomes them.
//!
//! ## Keys
//!
//! React `data-testid` values stay verbatim; everything else derives under
//! one prefix — the root testid `widget-editor-` (the sibling key-family
//! rule; the T175 audit's repair):
//!
//! | part | key |
//! |------|-----|
//! | root (`data-testid`) | `widget-editor-drawer` |
//! | scrim / aside panel | `widget-editor-drawer-scrim` / `widget-editor-drawer-panel` |
//! | header / title / close | `widget-editor-drawer-header` / `-title` / `-close` |
//! | body scroll | `widget-editor-drawer-body` |
//! | title field | `widget-editor-title` |
//! | hidden branch connection label + select | `widget-editor-connection` / `widget-editor-connection-select` (trigger `-trigger` from `ui/select.rs`) |
//! | hidden branch SQL label | `widget-editor-sql` |
//! | SQL editor box (`data-testid`) | `dashboard-sql-editor` |
//! | workflow block / label | `widget-editor-workflow-block` / `widget-editor-workflow` |
//! | workflow select / read-only field | `widget-editor-workflow-select` / `widget-editor-workflow-readonly` |
//! | open-workflow-editor (`data-testid`) | `widget-open-workflow-editor` |
//! | refresh mode label + select | `widget-editor-refresh-mode` / `widget-editor-refresh-mode-select` |
//! | interval block / label / row | `widget-editor-refresh-interval` / `-label` / `-row` |
//! | interval value / unit select | `widget-editor-interval-value` / `widget-editor-interval-unit` |
//! | interval hint / warn (`data-testid`) | `widget-editor-interval-hint` / `refresh-sec-warn` |
//! | monitor card | T146's `monitor-schedule-*` family |
//! | enabled checkbox | `widget-editor-enabled` |
//! | view mode label + select | `widget-editor-view-mode` / `widget-editor-view-mode-select` |
//! | chart type label + select | `widget-editor-chart-type` / `widget-editor-chart-type-select` |
//! | y-axes label + field | `widget-editor-y-axes` / `widget-editor-y-axes-field` |
//! | alert card / enabled / fields | `widget-editor-alert` / `-enabled` / `-fields` |
//! | alert column / operator / threshold | `widget-editor-alert-column` / `-operator` / `-threshold` (fields `-field`, operator select `-select`) |
//! | footer / cancel / save (`data-testid`) | `widget-editor-drawer-footer` / `widget-editor-cancel` / `widget-editor-save` |
//!
//! Known deltas (documented, not silent): `Input` maps to the kit
//! `TextField` at React's `h-10` (40pt) in the mono 13px face (the
//! column-mapping mapping); the read-only workflow field is a static mono
//! box (Rune fields without `on_edit` cannot take a caret — React's
//! `readOnly` input keeps normal looks and text selection); `type="number"`
//! has no spinner and accepts any text (the parse rules stand in: JS
//! `Number` semantics, unparseable → 0, and a fractional typed interval
//! truncates to the whole second — `RefreshPolicyVm`'s `u32`, T112's
//! stance); kit button skins stand in for the React variants (`ghost` →
//! `Ghost`, default `primary` → `Contrast`, the T018/T022 mappings) with
//! `h-8`/`h-7` both at `ControlSize::Large` (the area precedent);
//! `shadow-xl` is `k.elevate(elevation.overlay)`; `space-y-*` are column
//! gaps; the checkboxes are the kit `Checkbox` (no `rounded border-edge`
//! hand-rolling).
//!
//! The file is split at the 800-line ceiling: `refresh.rs` carries the
//! `types/dashboard.ts` vocabulary, `state.rs` the view models and the
//! drawer state, and `body.rs` the form body half of the React component
//! (everything inside the scroll column).

mod body;
mod refresh;
mod state;

// The re-exports below serve the audit and the dashboard host track;
// the lib target alone reaches only some of them.
#[allow(unused_imports)]
pub use refresh::{
    clamp_refresh_sec, normalize_refresh_policy, refresh_policy_to_preset, sec_to_unit_and_value,
    should_warn_refresh_sec, IntervalUnit, RefreshPreset, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC,
};
#[allow(unused_imports)]
pub use state::{
    default_alert, default_hidden_sql, empty_draft, AlertMetricVm, AlertOperatorVm, AlertRuleVm,
    ConnectionOptionVm, WidgetDraftVm, WidgetEditorDrawerState, WidgetEditorSelect, WidgetSaveVm,
};

use std::rc::Rc;

use rune::{col, row, text, Color, El, TextStyle};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use crate::i18n::t;
use crate::icons::ICON_X;
use crate::ui::kit::kit;
use crate::views::dashboard::dashboard_panel::WorkflowListItemVm;

// ---- Geometry (Tailwind, verbatim) ------------------------------------------

/// React `max-w-md` on the aside.
const DRAWER_MAX_W: f32 = 448.0;
/// React `bg-black/40` on the scrim.
const SCRIM_ALPHA: f32 = 0.40;
/// React header / footer `px-4 py-3`.
const HEADER_PX: f32 = 16.0;
const HEADER_PY: f32 = 12.0;
/// React body `p-4` and `space-y-4`.
const BODY_PAD: f32 = 16.0;
const BODY_GAP: f32 = 16.0;
/// React footer `gap-2`.
const FOOTER_GAP: f32 = 8.0;

// ---- Keys -------------------------------------------------------------------

/// The drawer root (React `data-testid="widget-editor-drawer"`).
const ROOT_KEY: &str = "widget-editor-drawer";
/// The save button (React `data-testid="widget-editor-save"`).
const SAVE_KEY: &str = "widget-editor-save";

// ---- Builder ----------------------------------------------------------------

/// The `S` → drawer-state projection (the T112 `PanelStateFn` convention):
/// every field-level transition flows through it, so the host wires one
/// closure instead of one per control.
pub type DrawerStateFn<S> = Rc<dyn Fn(&mut S) -> &mut WidgetEditorDrawerState>;
type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;
type CloseFn<S> = Rc<dyn Fn(&mut S, &mut rune::Tx) + 'static>;
type SaveFn<S> = Rc<dyn Fn(&mut S, WidgetSaveVm, &mut rune::Tx) + 'static>;

/// Builder for the drawer, generic over the app state `S` that owns the
/// state slice (the ported-dialog pattern of T018/T112/T175).
#[allow(dead_code)] // reusable port; wired by the dashboard host track
pub struct WidgetEditorDrawer<'a, S: 'static> {
    state: &'a WidgetEditorDrawerState,
    /// React's `userWorkflows` prop.
    user_workflows: &'a [WorkflowListItemVm],
    /// `Date.now()` in Unix epoch millis, injected per build (the T146 card
    /// reads it).
    now_ms: i64,
    /// The SQL editor seam's host-built surface (the T069
    /// axis-configurator convention).
    sql_editor: Option<El>,
    database_field: Option<El>,
    stock_axes: Option<(&'a [String], El)>,
    stock_save_ready: bool,
    show_view_mode: bool,
    state_fn: Option<DrawerStateFn<S>>,
    on_close: Option<CloseFn<S>>,
    on_open_workflow_editor: Option<ActionFn<S>>,
    on_save: Option<SaveFn<S>>,
    edit_modal: bool,
    save_error: Option<&'static str>,
    monitor_dirty: bool,
    on_monitor_authorize: Option<ActionFn<S>>,
    on_monitor_revoke: Option<ActionFn<S>>,
}

#[allow(dead_code)] // reusable port; wired by the dashboard host track
/// Geometry only. Callers supply their actual fields and admitted actions.
pub(super) fn mount_drawer_shell(layer: &mut Vec<El>, panel: El) {
    layer.push(
        col()
            .key(format!("{ROOT_KEY}-scrim"))
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(Color::BLACK.alpha(SCRIM_ALPHA))
            .a11y_hidden(),
    );
    layer.push(
        row()
            .key(ROOT_KEY)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .justify_end()
            .child(panel),
    );
}

pub(super) fn drawer_panel(k: &Kit, header: El, body: El, footer: El) -> El {
    let aside = col()
        .key(format!("{ROOT_KEY}-panel"))
        .h_full()
        .w_full()
        .max_w(DRAWER_MAX_W)
        .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_base)
        .fill(k.c.bg_base)
        .child(header)
        .child(body)
        .child(footer);
    k.elevate(aside, &k.elevation.overlay)
}

pub(super) fn drawer_header(k: &Kit, title: &str, close: El) -> El {
    row()
        .key(format!("{ROOT_KEY}-header"))
        .w_full()
        .min_h(53.0)
        .shrink()
        .items_center()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .px(HEADER_PX)
        .py(HEADER_PY)
        .child(
            text(title)
                .key(format!("{ROOT_KEY}-title"))
                .font(TextStyle::new(14.0, 600.0))
                .color(k.c.text_base),
        )
        .child(close)
}

pub(super) fn drawer_footer(k: &Kit, cancel: El, save: El) -> El {
    row()
        .key(format!("{ROOT_KEY}-footer"))
        .w_full()
        .min_h(57.0)
        .shrink()
        .items_center()
        .justify_end()
        .gap(FOOTER_GAP)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .px(HEADER_PX)
        .py(HEADER_PY)
        .child(cancel)
        .child(save)
}

impl<'a, S: 'static> WidgetEditorDrawer<'a, S> {
    pub fn new(
        state: &'a WidgetEditorDrawerState,
        user_workflows: &'a [WorkflowListItemVm],
        now_ms: i64,
    ) -> Self {
        Self {
            state,
            user_workflows,
            now_ms,
            sql_editor: None,
            database_field: None,
            stock_axes: None,
            stock_save_ready: true,
            show_view_mode: true,
            state_fn: None,
            on_close: None,
            on_open_workflow_editor: None,
            on_save: None,
            edit_modal: false,
            save_error: None,
            monitor_dirty: false,
            on_monitor_authorize: None,
            on_monitor_revoke: None,
        }
    }

    pub(super) fn stock_axes(mut self, columns: &'a [String], preview: El) -> Self {
        self.stock_axes = Some((columns, preview));
        self
    }

    pub(super) fn stock_save_ready(mut self, ready: bool) -> Self {
        self.stock_save_ready = ready;
        self
    }

    pub(super) fn show_view_mode(mut self, show: bool) -> Self {
        self.show_view_mode = show;
        self
    }

    pub(super) fn database_field(mut self, field: El) -> Self {
        self.database_field = Some(field);
        self
    }

    /// The SQL editor seam: the host-built editing surface (the drawer
    /// paints it inside React's `h-40` border box; without a slot nothing
    /// paints there yet).
    pub fn sql_editor(mut self, editor: El) -> Self {
        self.sql_editor = Some(editor);
        self
    }

    /// The state projection every field-level transition flows through.
    pub fn state_fn(mut self, f: DrawerStateFn<S>) -> Self {
        self.state_fn = Some(f);
        self
    }

    /// React `onClose` (the header button and the footer cancel; React's
    /// scrim has no handler).
    pub fn on_close(self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_close_tx(move |state, _| f(state))
    }

    pub(super) fn on_close_tx(mut self, f: impl Fn(&mut S, &mut rune::Tx) + 'static) -> Self {
        self.on_close = Some(Rc::new(f));
        self
    }

    /// React `onOpenWorkflowEditor` (the open-workflow-editor link).
    pub fn on_open_workflow_editor(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_open_workflow_editor = Some(Rc::new(f));
        self
    }

    /// React `onSave` — fires only with a valid payload (a blocked save
    /// carries no action, React's early `return`).
    pub fn on_save(self, f: impl Fn(&mut S, WidgetSaveVm) + 'static) -> Self {
        self.on_save_tx(move |state, payload, _| f(state, payload))
    }

    pub(super) fn on_save_tx(
        mut self,
        f: impl Fn(&mut S, WidgetSaveVm, &mut rune::Tx) + 'static,
    ) -> Self {
        self.on_save = Some(Rc::new(f));
        self
    }

    pub(super) fn edit_modal(mut self, error: Option<&'static str>) -> Self {
        self.edit_modal = true;
        self.save_error = error;
        self
    }

    pub(super) fn monitor_dirty(mut self, dirty: bool) -> Self {
        self.monitor_dirty = dirty;
        self
    }

    /// The T146 card's authorize press (`change(false)`'s dispatch).
    pub fn on_monitor_authorize(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_monitor_authorize = Some(Rc::new(f));
        self
    }

    /// The T146 card's revoke press (`change(true)`'s dispatch).
    pub fn on_monitor_revoke(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_monitor_revoke = Some(Rc::new(f));
        self
    }

    /// Paints the drawer into `layer`; nothing at all while closed (React's
    /// `if (!open) return null`). The body's selects push their anchored
    /// listboxes into the layer as they build; anchored elements draw above
    /// later siblings, so the scrim and the root pushed after them still sit
    /// under the listboxes (the `ui/dialog.rs` order).
    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.state.open {
            return;
        }
        let k = kit(dark);
        let aside = self.aside(&k, dark, layer);
        mount_drawer_shell(layer, aside);
    }

    // ---- the aside ------------------------------------------------------------

    /// React's `<aside>`: `relative flex h-full w-full max-w-md flex-col
    /// border-l border-edge bg-surface shadow-xl`.
    fn aside(&self, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
        let panel = drawer_panel(k, self.header(k), self.body(k, dark, layer), self.footer(k));
        match (&self.on_close, self.edit_modal) {
            (Some(close), true) => {
                let close = Rc::clone(close);
                panel
                    .key("dashboard-widget-title-panel")
                    .role("dialog")
                    .label(t("dashboard.editWidget"))
                    .modal_tx(false, move |state: &mut S, tx| close(state, tx))
            }
            _ => panel,
        }
    }

    /// The header strip: `flex shrink-0 items-center justify-between
    /// border-b border-edge px-4 py-3` with the title and the ghost close
    /// button.
    fn header(&self, k: &Kit) -> El {
        let mut close = IconButton::new(&ICON_X)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Large) // React h-7 w-7, glyph h-4 w-4
            .label(t("common.close"));
        if let Some(on_close) = self.on_close.as_ref() {
            let on_close = Rc::clone(on_close);
            close = close.on_press_tx(move |s: &mut S, tx| on_close(s, tx));
        }
        let close = close.build(k).key(if self.edit_modal {
            "dashboard-widget-title-close".to_owned()
        } else {
            format!("{ROOT_KEY}-close")
        });

        let header = drawer_header(
            k,
            t(if self.state.is_new {
                "dashboard.newWidget"
            } else {
                "dashboard.editWidget"
            }),
            close,
        );
        if let Some(error) = self.save_error {
            col().w_full().shrink().child(header).child(
                text(t(error))
                    .key("dashboard-widget-edit-error")
                    .color(k.c.danger.fg)
                    .role("alert")
                    .wrap()
                    .px(16.0)
                    .py(8.0),
            )
        } else {
            header
        }
    }

    /// The footer strip: `flex shrink-0 justify-end gap-2 border-t
    /// border-edge px-4 py-3` with the cancel and save buttons.
    fn footer(&self, k: &Kit) -> El {
        drawer_footer(k, self.cancel_button(k), self.save_button(k))
    }

    /// The footer cancel: `variant="ghost" className="h-8 px-3 text-xs"`.
    fn cancel_button(&self, k: &Kit) -> El {
        let mut cancel = Button::new(t("common.cancel"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large); // React h-8 (the area mapping)
        if let Some(on_close) = self.on_close.as_ref() {
            let on_close = Rc::clone(on_close);
            cancel = cancel.on_press_tx(move |s: &mut S, tx| on_close(s, tx));
        }
        let key = if self.edit_modal {
            "dashboard-widget-title-cancel"
        } else {
            "widget-editor-cancel"
        };
        let cancel = cancel.build(k).h(32.0).key(key);
        if let (true, Some(close)) = (self.edit_modal, &self.on_close) {
            let close = Rc::clone(close);
            crate::ui::dialog::focused_enter(cancel, key.into(), move |s: &mut S, tx| close(s, tx))
        } else {
            cancel
        }
    }

    /// The footer save: `className="h-8 px-3 text-xs"` (React's default
    /// `primary` variant), `data-testid="widget-editor-save"`. React never
    /// disables it — a blocked `handleSave` just returns early — so the
    /// port keeps it pressable but carries no action while the payload is
    /// blocked (the same observable nothing).
    fn save_button(&self, k: &Kit) -> El {
        let mut save = Button::new(t("common.save"))
            .variant(ButtonVariant::Contrast) // React primary (the T018 mapping)
            .control_size(ControlSize::Large); // React h-8 px-3 text-xs
        let key = if self.edit_modal {
            "dashboard-widget-title-save"
        } else {
            SAVE_KEY
        };
        if !self.stock_save_ready {
            return save.disabled(true).build(k).h(32.0).key(key);
        }
        if let (Some(on_save), Some(payload)) = (&self.on_save, self.state.save_payload()) {
            let on_save = Rc::clone(on_save);
            let submit = move |s: &mut S, tx: &mut rune::Tx| on_save(s, payload.clone(), tx);
            save = save.on_press_tx(submit.clone());
            if self.edit_modal {
                return crate::ui::dialog::focused_enter(
                    save.build(k).h(32.0).key(key),
                    key.into(),
                    submit,
                );
            }
        }
        save.build(k).h(32.0).key(key)
    }
}
