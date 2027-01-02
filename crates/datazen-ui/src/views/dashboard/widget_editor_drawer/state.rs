
use rune::TextEdit;

use crate::components::chart::chart_canvas::{ChartConfig, ChartType};
use crate::views::dashboard::chart_widget_tile::TileViewMode;
use crate::views::dashboard::dashboard_panel::{
    HiddenSqlVm, RefreshModeVm, RefreshPolicyVm, WidgetLayoutVm,
};
use crate::views::dashboard::monitor_schedule_authorization::MonitorScheduleAuthorizationState;

use super::refresh::{
    clamp_refresh_sec, js_number, js_number_or_one, normalize_refresh_policy,
    refresh_policy_to_preset, sec_to_unit_and_value, IntervalUnit, RefreshPreset, MIN_REFRESH_SEC,
};


use datazen_ui_api::dashboard_types::{AlertChannel, AlertMetricKind};
pub use datazen_ui_api::dashboard_types::{
    AlertMetric as AlertMetricVm, AlertOperator as AlertOperatorVm, AlertRule as AlertRuleVm,
};

pub fn default_alert() -> AlertRuleVm {
    AlertRuleVm {
        metric: AlertMetricVm {
            kind: AlertMetricKind::Column,
            column: String::new(),
            agg: None,
        },
        op: AlertOperatorVm::Gt,
        threshold: 0.0,
        cooldown_sec: 300,
        channels: vec![AlertChannel::App],
    }
}

pub use crate::views::dashboard::dashboard_panel::PanelWidgetVm as WidgetDraftVm;

pub fn empty_draft(new_widget_id: &str) -> WidgetDraftVm {
    WidgetDraftVm {
        id: new_widget_id.to_owned(),
        title: String::new(),
        workflow_id: String::new(),
        view_mode: TileViewMode::Chart,
        chart_config: Some(ChartConfig {
            y_axes: vec!["v".to_owned()],
            ..Default::default()
        }),
        layout: WidgetLayoutVm {
            x: 0,
            y: 0,
            w: 6,
            h: 4,
        },
        refresh: RefreshPolicyVm::default(),
        enabled: true,
        alert: None,
    }
}

pub fn default_hidden_sql() -> HiddenSqlVm {
    HiddenSqlVm {
        connection_id: String::new(),
        sql: DEFAULT_HIDDEN_SQL.to_owned(),
    }
}

const DEFAULT_HIDDEN_SQL: &str = "SELECT 1 AS v";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectionOptionVm {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetSaveVm {
    pub widget: WidgetDraftVm,
    pub hidden_sql: Option<HiddenSqlVm>,
}

crate::ui::select::select_slot! {
    pub enum WidgetEditorSelect {
        Connection,
        Workflow,
        RefreshPreset,
        IntervalUnit,
        ViewMode,
        ChartType,
        ChartX,
        ChartY,
        AlertOperator,
    }
    on WidgetEditorDrawerState;
}


crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct WidgetEditorDrawerState {
        pub open: bool,
        pub original: Option<WidgetDraftVm>,
        pub original_hidden_sql: Option<HiddenSqlVm>,
        pub is_new: bool,
        pub dashboard_id: Option<String>,
        pub draft: WidgetDraftVm = empty_draft(""),
        pub hidden_connection_id: String,
        pub hidden_sql_edit: TextEdit = TextEdit::new(DEFAULT_HIDDEN_SQL),
        pub force_custom_refresh: bool,
        pub title_edit: TextEdit = TextEdit::new(String::new()),
        pub workflow_readonly_edit: TextEdit = TextEdit::new(String::new()),
        pub interval_edit: TextEdit = TextEdit::new(String::new()),
        pub y_axes_edit: TextEdit = TextEdit::new(String::new()),
        pub alert_column_edit: TextEdit = TextEdit::new(String::new()),
        pub threshold_edit: TextEdit = TextEdit::new(String::new()),
        pub open_select: Option<WidgetEditorSelect>,
        pub connections: Vec<ConnectionOptionVm>,
        pub monitor: MonitorScheduleAuthorizationState =
            MonitorScheduleAuthorizationState::default(),
    }
}

impl WidgetEditorDrawerState {
    pub fn hidden_mode(&self) -> bool {
        self.original_hidden_sql.is_some()
    }

    pub fn needs_resync(
        &self,
        open: bool,
        widget: Option<&WidgetDraftVm>,
        hidden_sql: Option<&HiddenSqlVm>,
    ) -> bool {
        open && (!self.open
            || self.original.as_ref() != widget
            || self.original_hidden_sql.as_ref() != hidden_sql)
    }

    pub fn begin_open(
        &mut self,
        widget: Option<&WidgetDraftVm>,
        hidden_sql: Option<&HiddenSqlVm>,
        is_new: bool,
        dashboard_id: Option<&str>,
        new_widget_id: &str,
    ) {
        self.open = true;
        self.is_new = is_new;
        self.dashboard_id = dashboard_id.filter(|id| !id.is_empty()).map(str::to_owned);
        self.original = widget.cloned();
        self.original_hidden_sql = hidden_sql.cloned();
        self.draft = widget
            .cloned()
            .unwrap_or_else(|| empty_draft(new_widget_id));
        let (connection, sql) = hidden_sql.map_or(("", DEFAULT_HIDDEN_SQL), |original| {
            (original.connection_id.as_str(), original.sql.as_str())
        });
        self.hidden_connection_id = connection.to_owned();
        self.hidden_sql_edit = TextEdit::new(sql);
        self.force_custom_refresh = false;
        self.open_select = None;
        self.title_edit = TextEdit::new(self.draft.title.clone());
        self.workflow_readonly_edit = TextEdit::new(self.draft.workflow_id.clone());
        self.sync_interval_edit();
        self.sync_y_axes_edit();
        self.sync_alert_edits();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.open_select = None;
    }

    pub fn deliver_connections(&mut self, connections: Vec<ConnectionOptionVm>) {
        self.connections = connections;
    }


    pub fn apply_title_text(&mut self) {
        self.draft.title = self.title_edit.text.clone();
    }

    pub fn set_hidden_connection(&mut self, id: &str) {
        self.hidden_connection_id = id.to_owned();
        self.open_select = None;
    }

    pub fn set_workflow(&mut self, id: &str) {
        self.draft.workflow_id = id.to_owned();
        self.open_select = None;
    }

    pub fn set_refresh_preset(&mut self, preset: RefreshPreset) {
        self.force_custom_refresh = preset == RefreshPreset::Custom;
        self.draft.refresh = match preset {
            RefreshPreset::Manual => RefreshPolicyVm {
                mode: RefreshModeVm::Manual,
                refresh_sec: None,
            },
            RefreshPreset::OnOpen => RefreshPolicyVm {
                mode: RefreshModeVm::OnOpen,
                refresh_sec: None,
            },
            RefreshPreset::Daily => RefreshPolicyVm {
                mode: RefreshModeVm::Interval,
                refresh_sec: Some(86400),
            },
            RefreshPreset::Hourly => RefreshPolicyVm {
                mode: RefreshModeVm::Interval,
                refresh_sec: Some(3600),
            },
            RefreshPreset::Custom => RefreshPolicyVm {
                mode: RefreshModeVm::Interval,
                refresh_sec: Some(clamp_refresh_sec(
                    self.draft.refresh.refresh_sec.unwrap_or(MIN_REFRESH_SEC),
                )),
            },
        };
        self.open_select = None;
        self.sync_interval_edit();
    }

    pub fn apply_interval_text(&mut self) {
        let val = js_number_or_one(&self.interval_edit.text);
        let (unit, _) = self.derived_interval();
        let total = (val * unit.multiplier() as f64).max(MIN_REFRESH_SEC as f64) as u32;
        self.draft.refresh.refresh_sec = Some(total);
        self.sync_interval_edit();
    }

    pub fn set_interval_unit(&mut self, unit: IntervalUnit) {
        let (_, value) = self.derived_interval();
        let total = clamp_refresh_sec(value.saturating_mul(unit.multiplier()));
        self.draft.refresh.refresh_sec = Some(total);
        self.open_select = None;
        self.sync_interval_edit();
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.draft.enabled = enabled;
    }

    pub fn set_view_mode(&mut self, mode: TileViewMode) {
        self.draft.view_mode = mode;
        self.open_select = None;
    }

    pub fn set_chart_type(&mut self, chart_type: ChartType) {
        let config = self.draft.chart_config.clone().unwrap_or_default();
        self.draft.chart_config = Some(ChartConfig {
            chart_type,
            ..config
        });
        self.open_select = None;
    }

    pub fn apply_y_axes_text(&mut self) {
        let axes: Vec<String> = self
            .y_axes_edit
            .text
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if let Some(config) = self.draft.chart_config.as_mut() {
            config.y_axes = axes;
        }
        self.sync_y_axes_edit();
    }

    pub fn set_alert_enabled(&mut self, enabled: bool) {
        self.draft.alert = if enabled {
            Some(self.draft.alert.clone().unwrap_or_else(default_alert))
        } else {
            None
        };
        self.sync_alert_edits();
    }

    pub fn apply_alert_column_text(&mut self) {
        if let Some(alert) = self.draft.alert.as_mut() {
            alert.metric.column = self.alert_column_edit.text.clone();
        }
    }

    pub fn set_alert_operator(&mut self, op: AlertOperatorVm) {
        if let Some(alert) = self.draft.alert.as_mut() {
            alert.op = op;
        }
        self.open_select = None;
    }

    pub fn apply_threshold_text(&mut self) {
        if let Some(alert) = self.draft.alert.as_mut() {
            let n = js_number(&self.threshold_edit.text).unwrap_or(0.0);
            alert.threshold = n;
            let text = format!("{n}");
            if self.threshold_edit.text != text {
                self.threshold_edit.replace_text(text);
            }
        }
    }


    pub(super) fn choose(&mut self, field: WidgetEditorSelect, value: &str) {
        use WidgetEditorSelect as Field;
        match field {
            Field::Connection => self.set_hidden_connection(value),
            Field::Workflow => self.set_workflow(value),
            Field::RefreshPreset => self.set_refresh_preset(RefreshPreset::from_str(value)),
            Field::IntervalUnit => self.set_interval_unit(IntervalUnit::from_str(value)),
            Field::ChartType => self.set_chart_type(ChartType::from_str(value)),
            Field::ViewMode => self.set_view_mode(TileViewMode::from_str(value)),
            Field::AlertOperator => self.set_alert_operator(AlertOperatorVm::from_str(value)),
            Field::ChartX | Field::ChartY => {
                let config = self.draft.chart_config.get_or_insert_with(Default::default);
                if field == Field::ChartX {
                    config.x_axis = Some(value.to_owned());
                } else {
                    config.y_axes = vec![value.to_owned()];
                }
                self.close_select();
            }
        }
    }


    pub fn derived_interval(&self) -> (IntervalUnit, u32) {
        sec_to_unit_and_value(self.draft.refresh.refresh_sec.unwrap_or(MIN_REFRESH_SEC))
    }

    pub fn interval_row_visible(&self) -> bool {
        matches!(self.draft.refresh.mode, RefreshModeVm::Interval)
            && (self.force_custom_refresh
                || refresh_policy_to_preset(
                    self.draft.refresh.mode,
                    self.draft.refresh.refresh_sec,
                ) == RefreshPreset::Custom)
    }

    pub fn monitor_card_pair(&self) -> Option<(&str, &str)> {
        if self.is_new {
            return None;
        }
        let widget = self.original.as_ref()?;
        if !matches!(widget.refresh.mode, RefreshModeVm::Interval) {
            return None;
        }
        let dashboard_id = self.dashboard_id.as_deref().filter(|id| !id.is_empty())?;
        Some((dashboard_id, widget.id.as_str()))
    }

    pub fn is_dirty(&self) -> bool {
        let widget_dirty = match &self.original {
            Some(original) => &self.draft != original,
            None => true,
        };
        let (connection, sql) = self
            .original_hidden_sql
            .as_ref()
            .map_or(("", DEFAULT_HIDDEN_SQL), |original| {
                (original.connection_id.as_str(), original.sql.as_str())
            });
        widget_dirty || self.hidden_connection_id != connection || self.hidden_sql_edit.text != sql
    }

    pub fn save_payload(&self) -> Option<WidgetSaveVm> {
        if self.draft.title.trim().is_empty() {
            return None;
        }
        if self.hidden_mode()
            && (self.hidden_connection_id.is_empty() || self.hidden_sql_edit.text.trim().is_empty())
        {
            return None;
        }
        let mut widget = self.draft.clone();
        widget.title = self.draft.title.trim().to_owned();
        widget.refresh = normalize_refresh_policy(&self.draft.refresh);
        Some(WidgetSaveVm {
            widget,
            hidden_sql: self.hidden_mode().then(|| HiddenSqlVm {
                connection_id: self.hidden_connection_id.clone(),
                sql: self.hidden_sql_edit.text.clone(),
            }),
        })
    }


    fn sync_interval_edit(&mut self) {
        let (_, value) = self.derived_interval();
        let text = value.to_string();
        if self.interval_edit.text != text {
            self.interval_edit.replace_text(text);
        }
    }

    fn sync_y_axes_edit(&mut self) {
        let joined = self
            .draft
            .chart_config
            .as_ref()
            .map_or_else(String::new, |config| config.y_axes.join(", "));
        if self.y_axes_edit.text != joined {
            self.y_axes_edit.replace_text(joined);
        }
    }

    fn sync_alert_edits(&mut self) {
        let (column, threshold) = match &self.draft.alert {
            Some(alert) => (alert.metric.column.clone(), alert.threshold),
            None => (String::new(), 0.0),
        };
        if self.alert_column_edit.text != column {
            self.alert_column_edit.replace_text(column);
        }
        let threshold = format!("{threshold}");
        if self.threshold_edit.text != threshold {
            self.threshold_edit.replace_text(threshold);
        }
    }
}
