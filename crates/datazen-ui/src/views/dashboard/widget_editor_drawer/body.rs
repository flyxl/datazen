//! The body half of the T201 `WidgetEditorDrawer` port
//! (`packages/frontend/src/windows/dashboard/WidgetEditorDrawer.tsx`, the
//! `flex-1 space-y-4 overflow-auto p-4` column and everything inside it):
//! the title field, the hidden-SQL pair (connection select + the SQL
//! editor seam's border box) or the workflow source (select or read-only
//! field plus the open-workflow-editor link), the refresh-mode preset
//! select with the value/unit interval row and the dense-interval warning,
//! the T146 monitor-schedule authorization card, the enabled checkbox, the
//! default-view select, the chart-type and y-axes fields under the chart
//! view, and the alert-rule card. The shared state, view models, geometry
//! constants and React testid keys it reads are the parent module's
//! privates.

use crate::ui::button::{self, KeyedButton};
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{col, text, El, ScrollSpec, TextStyle, Tx};
use rune_kit::{ButtonVariant, Kit};

use crate::components::chart::chart_canvas::ChartType;
use crate::i18n::t;
use crate::ui::field::TextField;
use crate::ui::palette;
use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;
use crate::views::dashboard::chart_widget_tile::TileViewMode;
use crate::views::dashboard::monitor_schedule_authorization::MonitorScheduleAuthorization;

use super::{
    refresh_policy_to_preset, should_warn_refresh_sec, AlertOperatorVm, IntervalUnit,
    RefreshPreset, WidgetEditorDrawer, WidgetEditorDrawerState, WidgetEditorSelect, BODY_GAP,
    BODY_PAD, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC, ROOT_KEY,
};

// ---- Geometry (Tailwind, verbatim) ------------------------------------------

/// React label blocks `space-y-1`.
const LABEL_GAP: f32 = 4.0;
/// React `Input` (`packages/ui/src/Input.tsx`): `h-10`.
const INPUT_H: f32 = 40.0;
/// React interval value input `w-24` / unit select `w-28`.
const INTERVAL_VALUE_W: f32 = 96.0;
const INTERVAL_UNIT_W: f32 = 112.0;
/// React interval row and checkbox labels `gap-2`.
const ROW_GAP: f32 = 8.0;
/// React SQL editor box `h-40`.
const SQL_BOX_H: f32 = 160.0;
/// React workflow block `space-y-2`.
const WF_BLOCK_GAP: f32 = 8.0;
/// React alert card `space-y-3` / `p-3` (and its fields' `space-y-3`).
const ALERT_GAP: f32 = 12.0;
const ALERT_PAD: f32 = 12.0;
/// React read-only field `px-3` / `rounded-[9px]` (the `Input` shell).
const READONLY_PX: f32 = 12.0;
const READONLY_RADIUS: f32 = 9.0;
/// React hint / warn lines `text-[11px]`.
const HINT_SIZE: f32 = 11.0;

/// React `Input`'s `font-mono text-[13px]`.
const MONO_INPUT: TextStyle = TextStyle::new(13.0, 400.0).mono();
/// The read-only workflow field's `font-mono text-xs`.
const MONO_READONLY: TextStyle = TextStyle::new(12.0, 400.0).mono();

/// React `text-xs` (12px / 400).
fn type_xs() -> TextStyle {
    TextStyle::new(12.0, 400.0)
}

/// React `text-[11px]` (11px / 400).
fn type_hint() -> TextStyle {
    TextStyle::new(HINT_SIZE, 400.0)
}

/// React's `CHART_TYPES` (the select's option order).
const CHART_TYPES: [ChartType; 5] = [
    ChartType::Bar,
    ChartType::Line,
    ChartType::Pie,
    ChartType::Scatter,
    ChartType::Area,
];
/// React's `ALERT_OPS` (the select's option order).
const ALERT_OPS: [AlertOperatorVm; 6] = [
    AlertOperatorVm::Gt,
    AlertOperatorVm::Gte,
    AlertOperatorVm::Lt,
    AlertOperatorVm::Lte,
    AlertOperatorVm::Eq,
    AlertOperatorVm::Neq,
];

// ---- Keys -------------------------------------------------------------------

/// The SQL editor box (React `data-testid="dashboard-sql-editor"`).
const SQL_BOX_KEY: &str = "dashboard-sql-editor";
/// The open-workflow-editor link (React testid).
const OPEN_WF_KEY: &str = "widget-open-workflow-editor";
/// The dense-interval warning (React testid).
const WARN_KEY: &str = "refresh-sec-warn";

impl<'a, S: 'static> WidgetEditorDrawer<'a, S> {
    /// A drawer can be replaced between drawing a field and receiving an edit.
    /// Recheck the owner at both dispatch points, including after IME changes.
    fn input(
        &self,
        key: &str,
        read: &'a rune::TextEdit,
        edit: fn(&mut WidgetEditorDrawerState) -> &mut rune::TextEdit,
        apply: fn(&mut WidgetEditorDrawerState),
    ) -> TextField<'a> {
        let field = TextField::new(key, read)
            .text_style(MONO_INPUT)
            .height(INPUT_H);
        let Some(get) = &self.state_fn else {
            return field.disabled(true);
        };
        let write = Rc::clone(get);
        let change = Rc::clone(get);
        field
            .on_edit(move |s: &mut S| match write(s) {
                Ok(form) => edit(form),
                Err(detached) => detached,
            })
            .on_change(move |s: &mut S, _| {
                if let Ok(form) = change(s) {
                    apply(form);
                }
            })
    }

    // ---- the body -------------------------------------------------------------

    /// React's `flex-1 space-y-4 overflow-auto p-4` form column.
    pub(super) fn body(&self, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
        let mut body = layout::pane(format!("{ROOT_KEY}-body"))
            .scroll(ScrollSpec {
                stick_bottom: false,
            }) // overflow-auto
            .padding(BODY_PAD)
            .gap(BODY_GAP) // space-y-4
            .child(self.title_block(k, dark));
        // React's `hiddenSqlProp != null ? (…) : (…)`: the hidden pair are
        // siblings of the column (the fragment), the workflow branch is its
        // own `space-y-2` block.
        if self.state.hidden_mode() {
            body = body
                .child(self.connection_block(k, layer))
                .children(self.database_field.iter().cloned())
                .child(self.sql_block(k));
        } else {
            body = body.child(self.workflow_block(k, layer));
        }
        body = body.child(self.refresh_mode_block(k, layer));
        if self.state.interval_row_visible() {
            body = body.child(self.interval_block(k, dark, layer));
        }
        if let Some(card) = self.monitor_card(dark) {
            body = body.child(card);
        }
        body = body.child(self.enabled_row(k));
        if self.show_view_mode {
            body = body.child(self.view_mode_block(k, layer));
        }
        // React's `draft.viewMode === 'chart' && draft.chartConfig` gate.
        if self.state.draft.view_mode == TileViewMode::Chart {
            if let Some((columns, preview)) = &self.stock_axes {
                body = body
                    .child(preview.clone())
                    .child(self.chart_type_block(k, layer));
                if !columns.is_empty() {
                    body = body.child(self.stock_axis_selects(columns, k, layer));
                }
            } else if self.state.draft.chart_config.is_some() {
                body = body
                    .child(self.chart_type_block(k, layer))
                    .child(self.y_axes_block(k, dark));
            }
        }
        body.child(self.alert_card(k, dark, layer))
    }

    /// The title field: `<label className="block space-y-1">` with the
    /// muted caption and the `Input`.
    fn title_block(&self, k: &Kit, dark: bool) -> El {
        label_block(
            "widget-editor-title",
            t("dashboard.widgetTitle"),
            k,
            self.title_field(dark),
        )
    }

    /// The title `Input` — the kit field at React's `h-10` in the mono face.
    fn title_field(&self, dark: bool) -> El {
        let key = if self.edit_modal {
            "dashboard-widget-title-input"
        } else {
            "widget-editor-title-field"
        };
        let k = crate::ui::kit::kit(dark);
        let mut field = self
            .input(
                key,
                &self.state.title_edit,
                |s| &mut s.title_edit,
                WidgetEditorDrawerState::apply_title_text,
            )
            .placeholder(t("dashboard.widgetTitlePlaceholder"))
            .framed(k, k.radius.md, k.c.page);
        if let (true, Some(save), Some(close)) = (self.edit_modal, &self.on_save, &self.on_close) {
            let (save, close, state_fn) =
                (Rc::clone(save), Rc::clone(close), self.state_fn.clone());
            field = field.on_key(move |state, event, tx| {
                if !tx.by_keys()
                    || event.mods != rune::Mods::default()
                    || !matches!(event.key, rune::Key::Enter | rune::Key::Escape)
                {
                    return false;
                }
                if let Some(form) = state_fn.as_ref().and_then(|get| get(state).ok()) {
                    if form.title_edit.preedit().is_some() {
                        return false;
                    }
                    if !tx.key_repeat() {
                        if event.key == rune::Key::Escape {
                            close(state, tx);
                        } else if let Some(payload) = form.save_payload() {
                            save(state, payload, tx);
                        }
                    }
                }
                true
            });
        }
        field.build(dark)
    }

    // ---- the hidden-SQL branch -------------------------------------------------

    /// The connection select's label block.
    fn connection_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let mut field = Select::from_pairs(
            "widget-editor-connection-select",
            self.state.connections.iter().map(|c| (&c.id, &c.name)),
        )
        .placeholder(t("common.selectConnection"));
        let id = &self.state.hidden_sql.connection_id;
        if !id.is_empty() {
            field = field.selected(id);
        }
        let select = self.select_field(WidgetEditorSelect::Connection, field, k, layer);
        label_block(
            "widget-editor-connection",
            t("dashboard.connection"),
            k,
            select,
        )
    }

    /// The SQL editor's label block: React's `h-40 overflow-hidden
    /// rounded-md border border-edge` box with the seam's surface inside.
    fn sql_block(&self, k: &Kit) -> El {
        let mut box_el = layout::full_column(SQL_BOX_KEY)
            .h(SQL_BOX_H)
            .radius(k.radius.md) // rounded-md
            .border(1.0, k.c.border_base) // border border-edge
            .clip_soft(0.0); // overflow-hidden (the T069 mapping)
        if let Some(editor) = &self.sql_editor {
            box_el = box_el.child(editor.clone());
        }
        label_block("widget-editor-sql", t("dashboard.sql"), k, box_el)
    }

    // ---- the workflow branch ---------------------------------------------------

    /// The `space-y-2` workflow block: the source field (select while the
    /// host lists workflows, else the read-only field) and, when the host
    /// offers the editor and a workflow is bound, the open-editor link.
    fn workflow_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let control = if self.user_workflows.is_empty() {
            self.workflow_readonly_field(k)
        } else {
            let mut field = Select::from_pairs(
                "widget-editor-workflow-select",
                self.user_workflows.iter().map(|w| (&w.id, &w.name)),
            )
            .placeholder(t("dashboard.selectWorkflow"));
            let id = &self.state.draft.workflow_id;
            if !id.is_empty() {
                field = field.selected(id);
            }
            self.select_field(WidgetEditorSelect::Workflow, field, k, layer)
        };
        let mut block =
            layout::stack("widget-editor-workflow-block", WF_BLOCK_GAP).child(label_block(
                "widget-editor-workflow",
                t("dashboard.workflowSource"),
                k,
                control,
            ));
        // React's `{onOpenWorkflowEditor && draft.workflowId && …}`.
        if self.on_open_workflow_editor.is_some() && !self.state.draft.workflow_id.is_empty() {
            block = block.child(self.open_workflow_editor_button(k));
        }
        block
    }

    /// React's read-only `Input value={draft.workflowId} readOnly
    /// className="font-mono text-xs"` — a static mono box (Rune fields
    /// without `on_edit` cannot take a caret).
    fn workflow_readonly_field(&self, k: &Kit) -> El {
        layout::full_row("widget-editor-workflow-readonly")
            .h(INPUT_H)
            .items_center()
            .px(READONLY_PX)
            .framed(k, READONLY_RADIUS, k.c.surface_weak) // React bg-surface-inset
            .child(
                k.base_text(
                    self.state.workflow_readonly_edit.text.clone(),
                    MONO_READONLY,
                )
                .truncate(),
            )
    }

    /// The open-workflow-editor link: `variant="ghost" className="h-7 px-2
    /// text-xs"`, `data-testid="widget-open-workflow-editor"`.
    fn open_workflow_editor_button(&self, k: &Kit) -> El {
        let mut button = button::large(t("dashboard.openWorkflowEditor"), ButtonVariant::Ghost); // React h-7 (the area mapping)
        if let Some(open) = &self.on_open_workflow_editor {
            let open = Rc::clone(open);
            button = button.on_press(move |s: &mut S| open(s));
        }
        button.build_keyed(k, OPEN_WF_KEY)
    }

    // ---- the refresh policy ----------------------------------------------------

    /// The refresh-mode preset select's label block.
    fn refresh_mode_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let refresh = &self.state.draft.refresh;
        let current = if self.state.force_custom_refresh {
            RefreshPreset::Custom
        } else {
            refresh_policy_to_preset(refresh.mode, refresh.refresh_sec)
        };
        let field = Select::from_pairs(
            "widget-editor-refresh-mode-select",
            RefreshPreset::ALL
                .iter()
                .map(|p| (p.as_str(), t(p.label_key()))),
        )
        .selected(current.as_str());
        let select = self.select_field(WidgetEditorSelect::RefreshPreset, field, k, layer);
        label_block(
            "widget-editor-refresh-mode",
            t("dashboard.refreshMode"),
            k,
            select,
        )
    }

    /// The interval block (`space-y-1`): the caption, the value/unit row,
    /// the minimum hint, and (while the policy warns) the amber line.
    fn interval_block(&self, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
        let (unit, _) = self.state.derived_interval();
        let mut block = layout::stack("widget-editor-refresh-interval", LABEL_GAP)
            .child(
                k.muted_text(t("dashboard.refreshInterval"), type_xs())
                    .key("widget-editor-refresh-interval-label"),
            )
            .child(
                layout::control_group("widget-editor-refresh-interval-row", ROW_GAP)
                    .child(self.interval_value_field(dark))
                    .child(self.interval_unit_select(unit, k, layer)),
            )
            .child(
                // t('dashboard.refreshSecHint', { min: MIN_REFRESH_SEC })
                k.muted_text(
                    t("dashboard.refreshSecHint").replace("{min}", &MIN_REFRESH_SEC.to_string()),
                    type_hint(),
                )
                .key("widget-editor-interval-hint"),
            );
        // React's `{refreshWarn && …}` amber line.
        if should_warn_refresh_sec(&self.state.draft.refresh) {
            block = block.child(
                // t('dashboard.refreshSecWarn', { sec: REFRESH_WARN_BELOW_SEC })
                text(
                    t("dashboard.refreshSecWarn")
                        .replace("{sec}", &REFRESH_WARN_BELOW_SEC.to_string()),
                )
                .key(WARN_KEY)
                .font(type_hint())
                .color(palette::alert_amber(dark)), // React text-amber-500
            );
        }
        block
    }

    /// The interval value `Input type="number" min={1}` at `w-24`.
    fn interval_value_field(&self, dark: bool) -> El {
        let field = self
            .input(
                "widget-editor-interval-value",
                &self.state.interval_edit,
                |s| &mut s.interval_edit,
                WidgetEditorDrawerState::apply_interval_text,
            )
            .width(INTERVAL_VALUE_W);
        field.build(dark)
    }

    /// The unit `Select` at `w-28`, over the derived unit.
    fn interval_unit_select(&self, unit: IntervalUnit, k: &Kit, layer: &mut Vec<El>) -> El {
        let field = Select::from_pairs(
            "widget-editor-interval-unit",
            IntervalUnit::ALL
                .iter()
                .map(|u| (u.as_str(), t(u.label_key()))),
        )
        .selected(unit.as_str())
        .width(INTERVAL_UNIT_W);
        self.select_field(WidgetEditorSelect::IntervalUnit, field, k, layer)
    }

    // ---- the monitor card ------------------------------------------------------

    /// The T146 card, mounted under React's gate (the saved widget's
    /// interval mode; see [`super::WidgetEditorDrawerState::monitor_card_pair`]).
    fn monitor_card(&self, dark: bool) -> Option<El> {
        self.state.monitor_card_pair()?;
        // Hosts without a monitor authorization port render the saved refresh
        // policy without an inert authorize/revoke action.
        if self.edit_modal && self.on_monitor_authorize.is_none() {
            return Some(
                text(t("dashboard.nativeIntervalAuthorizationUnavailable"))
                    .role("status")
                    .font(type_hint())
                    .color(crate::ui::kit::kit(dark).c.text_muted)
                    .wrap(),
            );
        }
        let mut card = MonitorScheduleAuthorization::<S>::new(&self.state.monitor, self.now_ms)
            .dirty(self.monitor_dirty || self.state.is_dirty());
        if let Some(authorize) = &self.on_monitor_authorize {
            let authorize = Rc::clone(authorize);
            card = card.on_authorize(move |s: &mut S| authorize(s));
        }
        if let Some(revoke) = &self.on_monitor_revoke {
            let revoke = Rc::clone(revoke);
            card = card.on_revoke(move |s: &mut S| revoke(s));
        }
        Some(card.build(dark))
    }

    // ---- the rest of the form --------------------------------------------------

    /// The enabled checkbox row: `flex items-center gap-2 text-xs text-fg`.
    fn enabled_row(&self, k: &Kit) -> El {
        let mut checkbox = Checkbox::new("widget-editor-enabled", self.state.draft.enabled)
            .label(t("dashboard.widgetEnabled"));
        if let Some(state_fn) = &self.state_fn {
            let state_fn = Rc::clone(state_fn);
            checkbox = checkbox.on_toggle(move |s: &mut S| {
                if let Ok(form) = state_fn(s) {
                    form.set_enabled(!form.draft.enabled);
                }
            });
        }
        checkbox.build(k)
    }

    /// The default-view select's label block.
    fn view_mode_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let field = Select::from_pairs(
            "widget-editor-view-mode-select",
            [
                (TileViewMode::Chart.as_str(), t("dashboard.viewChart")),
                (TileViewMode::Table.as_str(), t("dashboard.viewTable")),
            ],
        )
        .selected(self.state.draft.view_mode.as_str());
        let select = self.select_field(WidgetEditorSelect::ViewMode, field, k, layer);
        label_block(
            "widget-editor-view-mode",
            t("dashboard.defaultView"),
            k,
            select,
        )
    }

    /// The chart-type select's label block — the raw React labels
    /// (`bar` / `line` / …, never localized).
    fn chart_type_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let field = Select::new(
            "widget-editor-chart-type-select",
            &CHART_TYPES.map(|item| item.as_str()),
        )
        .current(
            self.state
                .draft
                .chart_config
                .as_ref()
                .map(|value| value.chart_type.as_str()),
        );
        let select = self.select_field(WidgetEditorSelect::ChartType, field, k, layer);
        label_block(
            "widget-editor-chart-type",
            t("dashboard.chartType"),
            k,
            select,
        )
    }

    fn stock_axis_selects(&self, columns: &[String], k: &Kit, layer: &mut Vec<El>) -> El {
        let config = self.state.draft.chart_config.as_ref();
        let x = self.select_field(
            WidgetEditorSelect::ChartX,
            Select::new("widget-editor-stock-x", columns)
                .current(config.and_then(|c| c.x_axis.as_deref()))
                .placeholder(t("chart.xAxis")),
            k,
            layer,
        );
        let y = self.select_field(
            WidgetEditorSelect::ChartY,
            Select::new("widget-editor-stock-y", columns)
                .current(config.and_then(|c| c.y_axes.first().map(String::as_str)))
                .placeholder(t("dashboard.yAxis")),
            k,
            layer,
        );
        col()
            .w_full()
            .gap(BODY_GAP)
            .child(label_block(
                "widget-editor-stock-x-field",
                t("chart.xAxis"),
                k,
                x,
            ))
            .child(label_block(
                "widget-editor-stock-y-field",
                t("dashboard.yAxis"),
                k,
                y,
            ))
    }

    /// The y-axes `Input` (placeholder `v, count`) — React's
    /// `value={yAxes.join(', ')}` over the split/trim/filter parse.
    fn y_axes_block(&self, k: &Kit, dark: bool) -> El {
        let field = self
            .input(
                "widget-editor-y-axes-field",
                &self.state.y_axes_edit,
                |s| &mut s.y_axes_edit,
                WidgetEditorDrawerState::apply_y_axes_text,
            )
            .placeholder("v, count");
        label_block(
            "widget-editor-y-axes",
            t("dashboard.yAxis"),
            k,
            field.build(dark),
        )
    }

    /// The alert card: `space-y-3 rounded-md border border-edge p-3` with
    /// the enable checkbox and (while a rule is armed) the column /
    /// operator / threshold fields.
    fn alert_card(&self, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
        let mut checkbox = Checkbox::new(
            "widget-editor-alert-enabled",
            self.state.draft.alert.is_some(),
        )
        .label(t("dashboard.alertEnabled"));
        if let Some(state_fn) = &self.state_fn {
            let state_fn = Rc::clone(state_fn);
            checkbox = checkbox.on_toggle(move |s: &mut S| {
                if let Ok(form) = state_fn(s) {
                    form.set_alert_enabled(form.draft.alert.is_none());
                }
            });
        }
        let mut card = layout::stack("widget-editor-alert", ALERT_GAP) // space-y-3
            .radius(k.radius.md) // rounded-md
            .border(1.0, k.c.border_base) // border border-edge
            .padding(ALERT_PAD) // p-3
            .child(checkbox.build(k));
        // React's `{draft.alert && …}` fields block.
        if self.state.draft.alert.is_some() {
            card = card.child(self.alert_fields(k, dark, layer));
        }
        card
    }

    /// The armed rule's `space-y-3` fields block.
    fn alert_fields(&self, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
        layout::stack("widget-editor-alert-fields", ALERT_GAP) // space-y-3
            .child(self.alert_column_block(k, dark))
            .child(self.alert_operator_block(k, layer))
            .child(self.alert_threshold_block(k, dark))
    }

    /// The alert metric column `Input` (placeholder `v`).
    fn alert_column_block(&self, k: &Kit, dark: bool) -> El {
        let field = self
            .input(
                "widget-editor-alert-column-field",
                &self.state.alert_column_edit,
                |s| &mut s.alert_column_edit,
                WidgetEditorDrawerState::apply_alert_column_text,
            )
            .placeholder("v");
        label_block(
            "widget-editor-alert-column",
            t("dashboard.alertColumn"),
            k,
            field.build(dark),
        )
    }

    /// The operator select — the raw React labels (`>`, `>=`, …).
    fn alert_operator_block(&self, k: &Kit, layer: &mut Vec<El>) -> El {
        let field = Select::new(
            "widget-editor-alert-operator-select",
            &ALERT_OPS.map(|item| item.as_str()),
        )
        .current(
            self.state
                .draft
                .alert
                .as_ref()
                .map(|value| value.op.as_str()),
        );
        let select = self.select_field(WidgetEditorSelect::AlertOperator, field, k, layer);
        label_block(
            "widget-editor-alert-operator",
            t("dashboard.alertOperator"),
            k,
            select,
        )
    }

    /// The threshold `Input type="number"`.
    fn alert_threshold_block(&self, k: &Kit, dark: bool) -> El {
        let field = self.input(
            "widget-editor-alert-threshold-field",
            &self.state.threshold_edit,
            |s| &mut s.threshold_edit,
            WidgetEditorDrawerState::apply_threshold_text,
        );
        label_block(
            "widget-editor-alert-threshold",
            t("dashboard.alertThreshold"),
            k,
            field.build(dark),
        )
    }

    // ---- the shared select -----------------------------------------------------

    /// A choice always updates the same field that owns the listbox.
    fn select_field(
        &self,
        which: WidgetEditorSelect,
        field: Select,
        k: &Kit,
        layer: &mut Vec<El>,
    ) -> El {
        let mut select = field.open(self.state.open_select == Some(which));
        // The kit's contract: an enabled select must be able to open (the
        // handlers no-op without the projection).
        let toggle = self.state_fn.clone();
        select = select.on_toggle(move |s: &mut S| {
            if let Some(form) = toggle.as_ref().and_then(|get| get(s).ok()) {
                form.toggle_select(which);
            }
        });
        let close = self.state_fn.clone();
        select = select.on_close(move |s: &mut S| {
            if let Some(form) = close.as_ref().and_then(|get| get(s).ok()) {
                form.close_select();
            }
        });
        let choose = self.state_fn.clone();
        select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
            if let Some(form) = choose.as_ref().and_then(|get| get(s).ok()) {
                form.choose(which, value);
            }
        });
        select.build(k, layer)
    }
}

/// React's `<label className="block space-y-1">`: the muted `text-xs`
/// caption above the control (the caption carries `{key}-label` so audits
/// can read it).
fn label_block(key: &str, label: &str, k: &Kit, control: El) -> El {
    layout::stack(key, LABEL_GAP) // space-y-1
        .child(
            k.muted_text(label, type_xs()).key(format!("{key}-label")), // text-fg-muted
        )
        .child(control)
}
