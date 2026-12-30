//! Live field bindings for the shared Dashboard report editor.
use std::collections::BTreeMap;

use crate::{
    i18n::t,
    sql_editor::{highlight_with_palette, SyntaxPalette},
    state_def::AppState,
};
use datazen_ui_api::{
    dashboard_types::{AlertRule, RefreshMode, RefreshPolicy, ViewMode},
    native_dashboard_sql_add::DatabaseOptions,
    native_dashboard_widget_edit::{
        EditReport, EditorDetails, EditorSource, LeaseId, SqlSource, Target,
    },
};
use rune::{El, TextEdit};
use rune_kit::{CodeEditor, Kit};

use super::super::widget_editor_drawer::{
    AlertMetricVm, AlertOperatorVm, AlertRuleVm, ConnectionOptionVm, WidgetDraftVm,
    WidgetEditorDrawer, WidgetEditorDrawerState,
};
use super::{
    super::{
        chart_widget_tile::TileViewMode,
        dashboard_panel::{HiddenSqlVm, RefreshModeVm, RefreshPolicyVm},
        query_result_chart,
    },
    Draft, PresentationDraft,
};

pub(super) struct Settings {
    revision: String,
    form: WidgetEditorDrawerState,
    original_sql: Option<SqlSource>,
    original_chart: Option<datazen_ui_api::ChartConfig>,
    sql: TextEdit,
    catalogs: BTreeMap<String, DatabaseOptions>,
    selected_databases: BTreeMap<String, String>,
    open_database: Option<String>,
    target: Target,
}

impl Settings {
    pub(super) fn open(
        state: &mut AppState,
        target: &Target,
        title: &str,
        details: &EditorDetails,
        presentation: Option<&PresentationDraft>,
    ) -> Self {
        let original_sql = match &details.source {
            EditorSource::Sql(source) => Some(source.clone()),
            EditorSource::Workflow { .. } => None,
        };
        let hidden = original_sql.as_ref().map(|source| HiddenSqlVm {
            connection_id: source.connection_id.clone(),
            sql: source.sql.clone(),
        });
        let original_chart = presentation
            .map(|p| p.config.clone())
            .or_else(|| details.chart_config.clone());
        let view_mode = presentation.map_or(details.view_mode, |presentation| {
            match presentation.display {
                super::Display::Chart => ViewMode::Chart,
                super::Display::Table => ViewMode::Table,
            }
        });
        let widget = WidgetDraftVm {
            id: target.widget_id.clone(),
            title: title.to_owned(),
            workflow_id: target.workflow_id.clone(),
            view_mode: if view_mode == ViewMode::Chart {
                TileViewMode::Chart
            } else {
                TileViewMode::Table
            },
            chart_config: original_chart.as_ref().map(query_result_chart::render_vm),
            layout: Default::default(),
            refresh: RefreshPolicyVm {
                mode: RefreshModeVm::from_str(details.refresh.mode.as_str()),
                refresh_sec: details.refresh.refresh_sec,
            },
            enabled: details.enabled,
            alert: details.alert.as_ref().map(alert_vm),
        };
        let mut form = WidgetEditorDrawerState::default();
        form.begin_open(
            Some(&widget),
            hidden.as_ref(),
            false,
            Some(&target.board_id),
            "",
        );
        if let EditorSource::Workflow { name } = &details.source {
            form.workflow_readonly_edit = TextEdit::new(name.clone());
        }
        let mut catalogs = BTreeMap::new();
        let mut selected_databases = BTreeMap::new();
        if let Some(source) = original_sql.as_ref() {
            let mut profiles = state.desktop.list_connections().unwrap_or_default();
            profiles.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
            let mut name_counts = BTreeMap::new();
            for profile in &profiles {
                *name_counts.entry(profile.name.clone()).or_insert(0) += 1;
            }
            let mut connections = Vec::new();
            for profile in profiles {
                if let Some(mut catalog) =
                    state.desktop.native_dashboard_editor_databases(&profile.id)
                {
                    if profile.id == source.connection_id {
                        if let Some(database) = source.database.as_ref() {
                            if !catalog.names.contains(database) {
                                catalog.names.push(database.clone());
                            }
                            selected_databases.insert(profile.id.clone(), database.clone());
                        }
                    }
                    let unique_label = if name_counts[&profile.name] > 1 {
                        format!("{} ({})", profile.name, profile.id)
                    } else {
                        profile.name
                    };
                    connections.push(ConnectionOptionVm {
                        id: profile.id.clone(),
                        name: unique_label,
                    });
                    catalogs.insert(profile.id, catalog);
                }
            }
            if !catalogs.contains_key(&source.connection_id) {
                let names = source.database.iter().cloned().collect();
                catalogs.insert(
                    source.connection_id.clone(),
                    DatabaseOptions {
                        names,
                        default: source.database.clone(),
                    },
                );
                connections.push(ConnectionOptionVm {
                    id: source.connection_id.clone(),
                    name: source.connection_id.clone(),
                });
            }
            form.deliver_connections(connections);
        }
        if let Some((board, widget)) = form.monitor_card_pair() {
            let (board, widget) = (board.to_owned(), widget.to_owned());
            form.monitor.begin_resync(&board, &widget);
            match state.desktop.native_dashboard_schedule_grant(target) {
                Ok(Some(grant)) => {
                    form.monitor
                        .deliver_grant(grant_vm(grant), form.monitor.request_epoch);
                }
                Ok(None) => {}
                Err(error) => {
                    form.monitor.deliver_resync_error(
                        crate::i18n::translate_for_view(
                            None,
                            state.builtin_language(),
                            schedule_error(error),
                        )
                        .to_owned(),
                        form.monitor.request_epoch,
                    );
                }
            }
        }
        Self {
            target: target.clone(),
            revision: details.revision.clone(),
            sql: TextEdit::new(hidden.map(|sql| sql.sql).unwrap_or_default()),
            form,
            original_sql,
            original_chart,
            catalogs,
            selected_databases,
            open_database: None,
        }
    }

    fn database(&self, connection: &str) -> Option<&str> {
        self.selected_databases
            .get(connection)
            .map(String::as_str)
            .or_else(|| self.catalogs.get(connection)?.default.as_deref())
    }

    fn is_dirty(&self) -> bool {
        self.form.is_dirty()
            || self.original_sql.as_ref().is_some_and(|source| {
                self.selected_databases
                    .get(&source.connection_id)
                    .is_some_and(|db| Some(db) != source.database.as_ref())
            })
    }

    pub(super) fn execution_settings_changed(&self) -> bool {
        self.form.original.as_ref().is_some_and(|original| {
            original.refresh != self.form.draft.refresh
                || original.enabled != self.form.draft.enabled
                || original.alert != self.form.draft.alert
        })
    }

    pub(super) fn request(&self, lease: LeaseId, retained: bool) -> Option<EditReport> {
        if self.form.title_edit.preedit().is_some()
            || self.sql.preedit().is_some()
            || super::validate_title(&self.form.title_edit.text).is_err()
        {
            return None;
        }
        let payload = self.form.save_payload()?;
        let sql = match payload.hidden_sql {
            Some(sql) => {
                let database = self.database(&sql.connection_id).map(str::to_owned);
                // A pre-existing recipe without an explicit database can still
                // save non-source fields without changing its execution target.
                let original = self.original_sql.as_ref()?;
                Some(
                    if sql.connection_id == original.connection_id
                        && sql.sql == original.sql
                        && !self.selected_databases.contains_key(&sql.connection_id)
                    {
                        original.clone()
                    } else {
                        SqlSource {
                            connection_id: sql.connection_id,
                            database: Some(database?),
                            sql: sql.sql,
                        }
                    },
                )
            }
            None => None,
        };
        let alert = match payload.alert {
            Some(rule) => Some(alert_rule(rule)?),
            None => None,
        };
        let chart_config =
            payload
                .widget
                .chart_config
                .as_ref()
                .map(|next| match self.original_chart.as_ref() {
                    Some(old) => {
                        query_result_chart::config_update(old, next).unwrap_or_else(|| old.clone())
                    }
                    None => query_result_chart::to_api_config(next),
                });
        Some(EditReport {
            lease,
            revision: self.revision.clone(),
            title: payload.widget.title,
            original_sql: self.original_sql.clone(),
            sql,
            refresh: RefreshPolicy {
                mode: match payload.widget.refresh.mode {
                    RefreshModeVm::Manual => RefreshMode::Manual,
                    RefreshModeVm::OnOpen => RefreshMode::OnOpen,
                    RefreshModeVm::Interval => RefreshMode::Interval,
                },
                refresh_sec: payload.widget.refresh.refresh_sec,
            },
            enabled: payload.widget.enabled,
            alert,
            chart_config,
            display: retained.then_some(match payload.widget.view_mode {
                TileViewMode::Chart => super::Display::Chart,
                TileViewMode::Table => super::Display::Table,
            }),
        })
    }
}

fn alert_vm(rule: &AlertRule) -> AlertRuleVm {
    AlertRuleVm {
        metric: AlertMetricVm {
            kind: rule.metric.kind.as_str().to_owned(),
            column: rule.metric.column.clone(),
            agg: rule.metric.agg.map(|agg| agg.as_str().to_owned()),
        },
        op: AlertOperatorVm::from_str(rule.op.as_str()),
        threshold: rule.threshold,
        cooldown_sec: rule.cooldown_sec,
        channels: rule
            .channels
            .iter()
            .map(|ch| ch.as_str().to_owned())
            .collect(),
    }
}

fn alert_rule(rule: AlertRuleVm) -> Option<AlertRule> {
    if !rule.threshold.is_finite() {
        return None;
    }
    serde_json::from_value(serde_json::json!({
        "metric": { "kind": rule.metric.kind, "column": rule.metric.column, "agg": rule.metric.agg },
        "op": rule.op.as_str(), "threshold": rule.threshold, "cooldownSec": rule.cooldown_sec,
        "channels": rule.channels,
    })).ok()
}

fn settings_for(edit: &mut super::WidgetEdit, serial: u64) -> Option<&mut Settings> {
    if edit.serial != serial {
        return None;
    }
    edit.draft.as_mut()?.settings.as_mut()
}

fn current(state: &mut AppState, serial: u64) -> Option<&mut Settings> {
    settings_for(&mut state.native_dashboard_selection.widget_edit, serial)
}

fn grant_vm(
    grant: datazen_ui_api::native_dashboard_widget_edit::ScheduleGrant,
) -> super::super::monitor_schedule_authorization::MonitorGrantVm {
    super::super::monitor_schedule_authorization::MonitorGrantVm {
        expires_at: grant.expires_at,
        revoked: grant.revoked,
    }
}

fn schedule_error(
    error: datazen_ui_api::native_dashboard_widget_edit::ScheduleError,
) -> &'static str {
    use datazen_ui_api::native_dashboard_widget_edit::ScheduleError::*;
    match error {
        Unavailable => "dashboard.nativeIntervalAuthorizationUnavailable",
        Disabled => "dashboard.nativeScheduleDisabled",
        Stale => "dashboard.nativeWidgetTitleStale",
        UnsupportedRecipe => "dashboard.nativeScheduleUnsupportedRecipe",
    }
}

fn change_authorization(state: &mut AppState, serial: u64, revoke: bool) {
    let Some(settings) = current(state, serial) else {
        return;
    };
    if settings.form.monitor_card_pair().is_none() || (!revoke && settings.is_dirty()) {
        return;
    }
    let (target, revision) = (settings.target.clone(), settings.revision.clone());
    settings.form.monitor.begin_change();
    let result = if revoke {
        state
            .desktop
            .revoke_native_dashboard_schedule(&target)
            .map(|()| None)
    } else {
        state
            .desktop
            .authorize_native_dashboard_schedule(&target, &revision)
            .map(Some)
    };
    let language = state.builtin_language();
    let Some(settings) = current(state, serial) else {
        return;
    };
    match result {
        Ok(Some(grant)) => settings
            .form
            .monitor
            .change_resolved_with_grant(grant_vm(grant)),
        Ok(None) => settings.form.monitor.change_resolved_revoked(),
        Err(error) => settings.form.monitor.change_failed(
            crate::i18n::translate_for_view(None, language, schedule_error(error)).to_owned(),
        ),
    }
}

pub(super) fn overlay(
    state: &AppState,
    draft: &Draft,
    serial: u64,
    dark: bool,
    k: &Kit,
    layer: &mut Vec<El>,
) {
    let Some(settings) = draft.settings.as_ref() else {
        return;
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64);
    let mut drawer = WidgetEditorDrawer::new(&settings.form, &[], now_ms)
        .edit_modal(draft.failure)
        .show_view_mode(draft.presentation.is_some())
        .stock_save_ready(
            settings
                .request(draft.lease.clone(), draft.presentation.is_some())
                .is_some(),
        )
        .guarded_state(move |state: &mut AppState| {
            settings_for(&mut state.native_dashboard_selection.widget_edit, serial)
                .map(|settings| &mut settings.form)
                .ok_or(&mut state.detached_input)
        })
        .on_close_tx(move |state, tx| state.cancel_widget_title_edit(serial, tx))
        .on_save_tx(move |state, _, tx| state.save_widget_title_edit(serial, tx))
        .monitor_dirty(settings.is_dirty())
        .on_monitor_authorize(move |state| change_authorization(state, serial, false))
        .on_monitor_revoke(move |state| change_authorization(state, serial, true));
    if settings.original_sql.is_some() {
        let connection = &settings.form.hidden_sql.connection_id;
        let databases = settings
            .catalogs
            .get(connection)
            .map_or(&[][..], |catalog| catalog.names.as_slice());
        let choose_for = connection.clone();
        let toggle_for = connection.clone();
        let database = super::super::report_database_field::build(
            "dashboard-widget-edit-database",
            databases,
            settings.database(connection),
            settings.open_database.as_ref() == Some(connection)
                && settings.form.open_select.is_none(),
            k,
            layer,
            move |state| {
                if let Some(settings) = current(state, serial) {
                    settings.form.close_select();
                    settings.open_database = if settings.open_database.as_ref() == Some(&toggle_for)
                    {
                        None
                    } else {
                        Some(toggle_for.clone())
                    };
                }
            },
            move |state| {
                if let Some(settings) = current(state, serial) {
                    settings.open_database = None;
                }
            },
            move |state, value| {
                if let Some(settings) = current(state, serial) {
                    if settings.form.hidden_sql.connection_id == choose_for {
                        settings
                            .selected_databases
                            .insert(choose_for.clone(), value.to_owned());
                    }
                    settings.open_database = None;
                }
            },
        );
        let theme = state.sql_syntax_theme();
        let palette = SyntaxPalette::live(theme, dark);
        let sql = CodeEditor::new(&settings.sql)
            .label(t("dashboard.sql"))
            .language("sql")
            .plain()
            .wrap(true)
            .height(158.0)
            .highlight_spans(move |sql| highlight_with_palette(sql, palette))
            .highlight_key((theme.id(), dark))
            .on_edit(super::widget_input(serial, |edit| {
                Some(&mut edit.draft.as_mut()?.settings.as_mut()?.sql)
            }))
            .on_change(move |state, _| {
                if let Some(settings) = current(state, serial) {
                    settings.form.set_hidden_sql(&settings.sql.text);
                }
            })
            .build(k)
            .key("dashboard-widget-edit-sql");
        drawer = drawer.database_field(database).sql_editor(sql);
    }
    drawer.build(dark, layer);
}
