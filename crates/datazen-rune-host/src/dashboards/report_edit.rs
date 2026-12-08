//! Save one widget and, when its SQL changes, bind a new immutable recipe.
//! Existing workspaces and retained artifacts keep their original ownership.
use super::{
    FileDashboardStore, FileWorkflowStore, WidgetRecord, host_scope, native_chart_config as chart,
    native_widget_edit::{self, TitleLease},
};
use datazen::workflow::domain::{
    model::{WorkflowDefinition, WorkflowStep, WorkflowVisibility},
    repository::{WorkflowDefinitionRepository, decode_definition},
};
use datazen_ui_api::native_dashboard_widget_edit::{
    EditReport, EditedReport, Error, Source, SqlSource, validate_title,
};
use serde_json::value::{RawValue, to_raw_value};
use sha2::{Digest, Sha256};

pub(crate) fn editor_revision(row: &WidgetRecord) -> Option<String> {
    Some(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(row).ok()?)
    ))
}

pub(crate) fn source(definition: &WorkflowDefinition) -> Option<SqlSource> {
    if definition.visibility != WorkflowVisibility::DashboardHidden || !definition.blocks.is_empty()
    {
        return None;
    }
    let [
        WorkflowStep::Query {
            sql,
            connection,
            database,
            ..
        },
    ] = definition.steps.as_slice()
    else {
        return None;
    };
    Some(SqlSource {
        connection_id: connection
            .as_ref()
            .or(definition.connection.as_ref())?
            .clone(),
        database: database.as_ref().or(definition.database.as_ref()).cloned(),
        sql: sql.clone(),
    })
}

pub(crate) struct RecipeEdit {
    /// The workflow seal is checked before publishing the linked dashboard.
    pub definition: WorkflowDefinition,
    pub refresh_binding: String,
}

impl FileDashboardStore {
    pub(crate) fn update_edited_report(
        &self,
        lease: TitleLease,
        request: EditReport,
        workflow_store: &FileWorkflowStore,
        next_recipe: Option<RecipeEdit>,
    ) -> Result<EditedReport, Error> {
        validate_title(&request.title)?;
        let mut live = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&live) {
            return Err(Error::Refused);
        }
        let index = native_widget_edit::exact(&live, &lease.target)?;
        if !matches!(
            lease.target.source,
            Source::SavedSqlReport | Source::QueryChart { .. } | Source::WorkflowTable { .. }
        ) {
            return Err(Error::Refused);
        }
        let title = request.title.trim();
        let old = &live.widgets[index];
        if editor_revision(old).as_deref() != Some(&request.revision) {
            return Err(Error::Stale);
        }
        let scope = host_scope();
        let definition = workflow_store
            .get_workflow(&scope, &old.workflow_id)
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Stale)?;
        let parsed = decode_definition(&definition.definition_yaml).map_err(|_| Error::Refused)?;
        if source(&parsed) != request.original_sql {
            return Err(Error::Stale);
        }
        let (_, raw, metadata) = self
            .rename_disk_snapshot(false)
            .map_err(native_widget_edit::error)?;
        native_widget_edit::compare(&lease, &raw, &metadata)?;
        let mut disk = chart::verified_document(&raw, &live).map_err(|_| Error::Stale)?;
        let mut candidate = live.clone();
        let capture_index = live
            .query_captures
            .iter()
            .position(|capture| capture.widget_id == old.id);
        let mut row = old.clone();
        row.title = title.to_owned();
        row.enabled = request.enabled;
        row.alert_json = request
            .alert
            .as_ref()
            .map(|rule| {
                if !rule.threshold.is_finite() {
                    return Err(Error::Refused);
                }
                serde_json::to_string(rule).map_err(|_| Error::Refused)
            })
            .transpose()?;
        row.refresh_mode = request.refresh.mode.as_str().to_owned();
        row.refresh_sec = match request.refresh.mode {
            datazen_ui_api::dashboard_types::RefreshMode::Interval => Some(
                request
                    .refresh
                    .refresh_sec
                    .ok_or(Error::Refused)?
                    .max(datazen_ui_api::dashboard_types::MIN_REFRESH_SEC),
            ),
            _ => None,
        };

        if let Some(recipe) = &next_recipe {
            row.workflow_id = recipe.definition.id.clone();
            if let Some(index) = capture_index {
                let capture = &mut candidate.query_captures[index];
                capture.workflow_id = row.workflow_id.clone();
                capture.refresh_binding = Some(recipe.refresh_binding.clone());
            }
        }
        if let Some(capture_index) = capture_index {
            let capture = &candidate.query_captures[capture_index];
            let old_json = old.chart_config_json.as_deref().ok_or(Error::Unavailable)?;
            let old_config: datazen_ui_api::ChartConfig =
                serde_json::from_str(old_json).map_err(|_| Error::Unavailable)?;
            let mut updated = old_json.to_owned();
            if let Some(config) = request
                .chart_config
                .as_ref()
                .filter(|config| **config != old_config)
            {
                chart::validate_config(&old_config, config, capture.displayed_source())
                    .map_err(|_| Error::Refused)?;
                updated = chart::update_config_json(old_json, &old_config, config)
                    .map_err(|_| Error::Refused)?;
            }
            let previous = chart::retained_display(old, &live.query_captures[capture_index], &live);
            let display = request.display.unwrap_or(previous);
            if display != previous || next_recipe.is_some() || row.enabled != old.enabled {
                candidate.widgets[index] = row.clone();
                updated = chart::encode_report_display(
                    &updated,
                    &candidate.query_captures[capture_index],
                    &candidate,
                    display,
                )
                .map_err(|_| Error::Refused)?;
            }
            row.chart_config_json = Some(updated);
        }
        if row == *old {
            return Ok(EditedReport {
                workflow_id: row.workflow_id,
                enabled: row.enabled,
            });
        }
        self.rename_disk_snapshot(true)
            .map_err(native_widget_edit::error)?;
        row.updated_at = chrono::Utc::now().to_rfc3339();
        patch_widget(&mut disk, index, &row)?;
        if let (Some(index), Some(_)) = (capture_index, next_recipe.as_ref()) {
            patch_row(
                &mut disk,
                "query_captures",
                index,
                &candidate.query_captures[index],
            )?;
        }
        let result = EditedReport {
            workflow_id: row.workflow_id.clone(),
            enabled: row.enabled,
        };
        candidate.widgets[index] = row;
        if !Self::catalog_is_valid(&candidate) {
            return Err(Error::Refused);
        }
        let raw_candidate = to_raw_value(&disk).map_err(|_| Error::Refused)?;
        native_widget_edit::verified(raw_candidate.get().as_bytes(), &candidate)?;
        let publish = || {
            self.publish_checked_document(&lease.original, &raw, &metadata, &disk, || true)
                .map_err(native_widget_edit::error)
        };
        if let Some(recipe) = next_recipe {
            workflow_store.publish_report_revision(&definition, recipe.definition, publish)?;
        } else {
            publish()?;
        }
        *live = candidate;
        Ok(result)
    }
}

type RawFields = std::collections::BTreeMap<String, Box<RawValue>>;

fn patch_row(
    disk: &mut RawFields,
    key: &str,
    index: usize,
    value: &impl serde::Serialize,
) -> Result<(), Error> {
    let mut rows: Vec<Box<RawValue>> =
        serde_json::from_str(disk.get(key).ok_or(Error::Stale)?.get())
            .map_err(|_| Error::Unavailable)?;
    *rows.get_mut(index).ok_or(Error::Stale)? = to_raw_value(value).map_err(|_| Error::Refused)?;
    disk.insert(
        key.to_owned(),
        to_raw_value(&rows).map_err(|_| Error::Refused)?,
    );
    Ok(())
}

fn patch_widget(disk: &mut RawFields, index: usize, row: &WidgetRecord) -> Result<(), Error> {
    let widgets: Vec<&RawValue> =
        serde_json::from_str(disk.get("widgets").ok_or(Error::Stale)?.get())
            .map_err(|_| Error::Unavailable)?;
    let mut fields = chart::raw_fields(widgets.get(index).ok_or(Error::Stale)?.get())
        .map_err(|_| Error::Unavailable)?;
    let current = to_raw_value(row).map_err(|_| Error::Refused)?;
    let replacement = chart::raw_fields(current.get()).map_err(|_| Error::Unavailable)?;
    for key in [
        "title",
        "workflowId",
        "chartConfigJson",
        "refreshMode",
        "refreshSec",
        "alertJson",
        "enabled",
        "updatedAt",
    ] {
        fields.insert(
            key.to_owned(),
            replacement.get(key).cloned().ok_or(Error::Unavailable)?,
        );
    }
    patch_row(disk, "widgets", index, &fields)
}
