//! Replace only the chart display configuration of one exact retained Query
//! widget. No workflow/connection path, execution, refresh, or query dispatch.
use super::{
    native_query::DashboardQueryCapture, DashboardDocument, FileDashboardStore, WidgetRecord,
};
use datazen_ui_api::{
    native_dashboard_board_rename::Error as DiskError,
    native_dashboard_workflow_widget::ProjectionDisplay, ChartConfig,
    NativeDashboardQueryChartConfigOutcome as Outcome,
    NativeDashboardQueryChartConfigRevision as Revision,
    NativeDashboardQueryChartConfigUpdate as Update,
    NativeDashboardQueryChartConfigUpdateError as Error, NativeDashboardQueryViewUpdate,
    NativeQueryArtifact,
};
use serde_json::value::{to_raw_value, RawValue};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

const MAX_CONFIG: usize = 64 * 1024;

pub(super) fn revision(row: &WidgetRecord, capture: &DashboardQueryCapture) -> Option<Revision> {
    if row.chart_config_json.as_ref()?.len() > MAX_CONFIG {
        return None;
    }
    let input = serde_json::to_vec(&(row, capture.config_projection())).ok()?;
    let mut hash = Sha256::new();
    hash.update(b"datazen-native-dashboard-query-chart-config-v1");
    hash.update(input);
    Some(Revision::from_host_revision(format!(
        "{:x}",
        hash.finalize()
    )))
}

const RETAINED_DISPLAY_KEY: &str = "datazenNativeRetainedDisplay";

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RetainedDisplay {
    version: u8,
    lifetime: String,
    display: ProjectionDisplay,
}

pub(super) fn retained_display(
    row: &WidgetRecord,
    capture: &DashboardQueryCapture,
    doc: &DashboardDocument,
) -> ProjectionDisplay {
    let Some(binding) = capture.lifetime_binding(doc) else {
        return ProjectionDisplay::Chart;
    };
    row.chart_config_json
        .as_deref()
        .filter(|json| json.len() <= MAX_CONFIG)
        .and_then(|json| raw_fields(json).ok())
        .and_then(|mut fields| fields.remove(RETAINED_DISPLAY_KEY))
        .and_then(|pref| serde_json::from_str::<RetainedDisplay>(pref.get()).ok())
        .filter(|pref| pref.version == 1 && pref.lifetime == binding)
        .map_or(ProjectionDisplay::Chart, |pref| pref.display)
}

pub(super) fn encode_report_display(
    config: &str,
    capture: &DashboardQueryCapture,
    doc: &DashboardDocument,
    display: ProjectionDisplay,
) -> Result<String, Error> {
    let mut fields = raw_fields(config).map_err(|_| Error::InvalidConfig)?;
    fields.insert(
        RETAINED_DISPLAY_KEY.into(),
        to_raw_value(&RetainedDisplay {
            version: 1,
            lifetime: capture.lifetime_binding(doc).ok_or(Error::Stale)?,
            display,
        })
        .map_err(|_| Error::InvalidConfig)?,
    );
    serde_json::to_string(&fields).map_err(|_| Error::InvalidConfig)
}

fn splice_value(source: &str, value: &RawValue, replacement: &str) -> Result<String, Error> {
    let before = value.get();
    let start = (before.as_ptr() as usize)
        .checked_sub(source.as_ptr() as usize)
        .ok_or(Error::Unavailable)?;
    let end = start.checked_add(before.len()).ok_or(Error::Unavailable)?;
    if source.get(start..end) != Some(before) {
        return Err(Error::Unavailable);
    }
    let mut out = source.to_owned();
    out.replace_range(start..end, replacement);
    Ok(out)
}

fn patch_retained_display(
    raw: &[u8],
    index: usize,
    pref: RetainedDisplay,
) -> Result<(Box<RawValue>, String), Error> {
    #[derive(serde::Deserialize)]
    struct Widgets<'a> {
        #[serde(borrow)]
        widgets: Vec<&'a RawValue>,
    }
    let doc = std::str::from_utf8(raw).map_err(|_| Error::Unavailable)?;
    let widgets: Widgets = serde_json::from_str(doc).map_err(|_| Error::Unavailable)?;
    let widget = widgets.widgets.get(index).ok_or(Error::Stale)?;
    raw_fields(widget.get()).map_err(|_| Error::Unavailable)?;
    let raw_widget: BTreeMap<String, &RawValue> =
        serde_json::from_str(widget.get()).map_err(|_| Error::Unavailable)?;
    let config = raw_widget
        .get("chartConfigJson")
        .ok_or(Error::Unavailable)?;
    let old: String = serde_json::from_str(config.get()).map_err(|_| Error::Unavailable)?;
    if old.len() > MAX_CONFIG {
        return Err(Error::InvalidConfig);
    }
    raw_fields(&old).map_err(|_| Error::Unavailable)?;
    let fields: BTreeMap<String, &RawValue> =
        serde_json::from_str(&old).map_err(|_| Error::Unavailable)?;
    let value = serde_json::to_string(&pref).map_err(|_| Error::InvalidConfig)?;
    let updated = if let Some(slot) = fields.get(RETAINED_DISPLAY_KEY) {
        splice_value(&old, slot, &value)?
    } else {
        let end = old
            .trim_end()
            .len()
            .checked_sub(1)
            .ok_or(Error::Unavailable)?;
        if old.as_bytes().get(end) != Some(&b'}') {
            return Err(Error::Unavailable);
        }
        let comma = if fields.is_empty() { "" } else { "," };
        let mut updated = old;
        updated.insert_str(end, &format!("{comma}\"{RETAINED_DISPLAY_KEY}\":{value}"));
        updated
    };
    if updated.len() > MAX_CONFIG {
        return Err(Error::InvalidConfig);
    }
    let replacement = serde_json::to_string(&updated).map_err(|_| Error::InvalidConfig)?;
    let patched = splice_value(doc, config, &replacement)?;
    Ok((
        RawValue::from_string(patched).map_err(|_| Error::Unavailable)?,
        updated,
    ))
}

impl FileDashboardStore {
    pub(crate) fn update_retained_query_view(
        &self,
        request: &NativeDashboardQueryViewUpdate,
        source: &NativeQueryArtifact,
    ) -> Result<Outcome, Error> {
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let index = current
            .widgets
            .iter()
            .position(|w| {
                w.dashboard_id == request.board_id
                    && w.id == request.widget_id
                    && w.workflow_id == request.workflow_id
                    && w.enabled
                    && w.view_mode == "chart"
            })
            .ok_or(Error::Stale)?;
        let row = &current.widgets[index];
        let capture = current
            .query_captures
            .iter()
            .find(|c| {
                c.board_id == request.board_id
                    && c.widget_id == request.widget_id
                    && c.workflow_id == request.workflow_id
            })
            .ok_or(Error::Stale)?;
        if capture.scope(&current).as_ref() != Some(&request.scope)
            || capture.displayed_source() != source
        {
            return Err(Error::Stale);
        }
        let expected = revision(row, capture).ok_or(Error::Unavailable)?;
        if expected != request.expected {
            return Err(Error::Stale);
        }
        let changed = retained_display(row, capture, &current) != request.display;
        let (original, raw, metadata) = self.rename_disk_snapshot(changed).map_err(disk_error)?;
        verified_document(&raw, &current)?;
        if !changed {
            return Ok(Outcome::Unchanged { revision: expected });
        }
        let (disk, updated) = patch_retained_display(
            &raw,
            index,
            RetainedDisplay {
                version: 1,
                lifetime: capture.lifetime_binding(&current).ok_or(Error::Stale)?,
                display: request.display,
            },
        )?;
        let mut candidate = row.clone();
        candidate.chart_config_json = Some(updated);
        let next = revision(&candidate, capture).ok_or(Error::InvalidConfig)?;
        let mut expected_document = current.clone();
        expected_document.widgets[index] = candidate.clone();
        verified_document(disk.get().as_bytes(), &expected_document)?;
        self.publish_checked_document(&original, &raw, &metadata, &disk, || true)
            .map_err(disk_error)?;
        current.widgets[index] = candidate;
        Ok(Outcome::Updated { revision: next })
    }

    /// Presentation only: retain the original workflow and captured data.
    pub(crate) fn edit_retained_presentation(
        &self,
        lease: super::native_widget_edit::TitleLease,
        title: &str,
        config: &ChartConfig,
        display: ProjectionDisplay,
        verified_source: impl Fn(&NativeQueryArtifact) -> bool,
    ) -> Result<Outcome, Error> {
        use datazen_ui_api::native_dashboard_widget_edit::{validate_title, Source};
        let Source::QueryChart { expected } = &lease.target.source else {
            return Err(Error::Stale);
        };
        validate_title(title).map_err(|_| Error::InvalidConfig)?;
        let title = title.trim();
        let mut doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&doc) {
            return Err(Error::Unavailable);
        }
        let t = &lease.target;
        let index = doc
            .widgets
            .iter()
            .position(|w| {
                w.dashboard_id == t.board_id
                    && w.id == t.widget_id
                    && w.workflow_id == t.workflow_id
                    && w.enabled
                    && w.view_mode == "chart"
            })
            .ok_or(Error::Stale)?;
        let row = &doc.widgets[index];
        let capture = doc
            .query_captures
            .iter()
            .find(|x| {
                x.board_id == t.board_id
                    && x.widget_id == t.widget_id
                    && x.workflow_id == t.workflow_id
            })
            .ok_or(Error::Stale)?;
        if revision(row, capture).as_ref() != Some(expected) {
            return Err(Error::Stale);
        }
        let source = capture.displayed_source();
        let old_json = row.chart_config_json.as_deref().ok_or(Error::Unavailable)?;
        let old: ChartConfig = serde_json::from_str(old_json).map_err(|_| Error::Unavailable)?;
        let display_changed = retained_display(row, capture, &doc) != display;
        let changed = row.title != title || &old != config || display_changed;
        let (_, raw, meta) = self.rename_disk_snapshot(changed).map_err(disk_error)?;
        super::native_widget_edit::compare(&lease, &raw, &meta).map_err(|_| Error::Stale)?;
        let mut disk = verified_document(&raw, &doc)?;
        if !verified_source(source) {
            return Err(Error::Unavailable);
        }
        if !changed {
            return Ok(Outcome::Unchanged {
                revision: expected.clone(),
            });
        }
        let mut updated = if display_changed {
            patch_retained_display(
                &raw,
                index,
                RetainedDisplay {
                    version: 1,
                    lifetime: capture.lifetime_binding(&doc).ok_or(Error::Stale)?,
                    display,
                },
            )?
            .1
        } else {
            old_json.to_owned()
        };
        if &old != config {
            validate_config(&old, config, source)?;
            updated = update_config_json(&updated, &old, config)?;
        }
        let mut candidate = row.clone();
        candidate.title = title.to_owned();
        candidate.chart_config_json = Some(updated);
        candidate.updated_at = chrono::Utc::now().to_rfc3339();
        let mut widgets: Vec<Box<RawValue>> =
            serde_json::from_str(disk.get("widgets").ok_or(Error::Unavailable)?.get())
                .map_err(|_| Error::Unavailable)?;
        let slot = widgets.get_mut(index).ok_or(Error::Stale)?;
        let mut fields = raw_fields(slot.get()).map_err(|_| Error::Unavailable)?;
        fields.insert(
            "title".into(),
            to_raw_value(&candidate.title).map_err(|_| Error::InvalidConfig)?,
        );
        fields.insert(
            "updatedAt".into(),
            to_raw_value(&candidate.updated_at).map_err(|_| Error::InvalidConfig)?,
        );
        fields.insert(
            "chartConfigJson".into(),
            to_raw_value(&candidate.chart_config_json).map_err(|_| Error::InvalidConfig)?,
        );
        *slot = to_raw_value(&fields).map_err(|_| Error::InvalidConfig)?;
        disk.insert(
            "widgets".into(),
            to_raw_value(&widgets).map_err(|_| Error::InvalidConfig)?,
        );
        let mut verify = doc.clone();
        verify.widgets[index] = candidate.clone();
        verified_document(
            to_raw_value(&disk)
                .map_err(|_| Error::InvalidConfig)?
                .get()
                .as_bytes(),
            &verify,
        )?;
        let next = revision(&candidate, capture).ok_or(Error::InvalidConfig)?;
        self.publish_checked_document(&lease.original, &raw, &lease.metadata, &disk, || {
            verified_source(source)
        })
        .map_err(disk_error)?;
        doc.widgets[index] = candidate;
        Ok(Outcome::Updated { revision: next })
    }

    pub(crate) fn update_query_chart_config(&self, request: &Update) -> Result<Outcome, Error> {
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !self.known_board_shape || !Self::catalog_is_valid(&current) {
            return Err(Error::Unavailable);
        }
        let index = current
            .widgets
            .iter()
            .position(|row| {
                row.id == request.widget_id
                    && row.dashboard_id == request.board_id
                    && row.workflow_id == request.workflow_id
                    && row.view_mode == "chart"
            })
            .ok_or(Error::Stale)?;
        let capture = current
            .query_captures
            .iter()
            .find(|link| {
                link.board_id == request.board_id
                    && link.widget_id == request.widget_id
                    && link.workflow_id == request.workflow_id
            })
            .ok_or(Error::Stale)?;
        let row = &current.widgets[index];
        let expected = revision(row, capture).ok_or(Error::Unavailable)?;
        if expected != request.expected {
            return Err(Error::Stale);
        }

        let old_json = row.chart_config_json.as_deref().ok_or(Error::Unavailable)?;
        let old: ChartConfig = serde_json::from_str(old_json).map_err(|_| Error::Unavailable)?;
        let changed = old != request.config;
        // A no-op still checks against the real existing file. It never opens
        // for writing or stages a replacement.
        let (original, raw, permissions) =
            self.rename_disk_snapshot(changed).map_err(disk_error)?;
        let mut disk = verified_document(&raw, &current)?;
        if !changed {
            return Ok(Outcome::Unchanged { revision: expected });
        }

        validate_config(&old, &request.config, capture.displayed_source())?;
        let new_json = update_config_json(old_json, &old, &request.config)?;
        let updated_at = chrono::Utc::now().to_rfc3339();
        let widget_array = disk.get("widgets").ok_or(Error::Unavailable)?;
        let mut widgets: Vec<Box<RawValue>> =
            serde_json::from_str(widget_array.get()).map_err(|_| Error::Unavailable)?;
        let raw_widget = widgets.get_mut(index).ok_or(Error::Stale)?;
        let mut fields = raw_fields(raw_widget.get()).map_err(|_| Error::Unavailable)?;
        fields.insert(
            "chartConfigJson".into(),
            to_raw_value(&new_json).map_err(|_| Error::InvalidConfig)?,
        );
        fields.insert(
            "updatedAt".into(),
            to_raw_value(&updated_at).map_err(|_| Error::Unavailable)?,
        );
        *raw_widget = to_raw_value(&fields).map_err(|_| Error::Unavailable)?;
        disk.insert(
            "widgets".into(),
            to_raw_value(&widgets).map_err(|_| Error::Unavailable)?,
        );

        let mut candidate_row = row.clone();
        candidate_row.chart_config_json = Some(new_json);
        candidate_row.updated_at = updated_at;
        let next = revision(&candidate_row, capture).ok_or(Error::InvalidConfig)?;
        // Same audited guarded temporary replacement as board rename. It
        // rechecks the exact bytes/permissions and, on Unix, held inode.
        self.publish_renamed_document(&original, &raw, &permissions, &disk)
            .map_err(disk_error)?;
        current.widgets[index] = candidate_row;
        Ok(Outcome::Updated { revision: next })
    }
}

fn disk_error(error: DiskError) -> Error {
    match error {
        DiskError::CatalogChanged => Error::Stale,
        DiskError::PersistFailed => Error::PersistFailed,
        _ => Error::Unavailable,
    }
}

pub(super) fn verified_document(
    raw: &[u8],
    expected: &DashboardDocument,
) -> Result<BTreeMap<String, Box<RawValue>>, Error> {
    let text = std::str::from_utf8(raw).map_err(|_| Error::Unavailable)?;
    let fields = raw_fields(text).map_err(|_| Error::Unavailable)?;
    if !super::known_dashboard_document(text, false) {
        return Err(Error::Unavailable);
    }
    // Compare the known catalog projection, never use it to rewrite disk.
    // Adjacent known/opaque widget fields, captures, and other raw values
    // remain exactly from the fresh source file.
    let parsed: DashboardDocument = serde_json::from_str(text).map_err(|_| Error::Unavailable)?;
    let before = serde_json::to_value(expected).map_err(|_| Error::Unavailable)?;
    if serde_json::to_value(parsed).map_err(|_| Error::Unavailable)? != before {
        return Err(Error::Stale);
    }
    Ok(fields)
}

pub(super) fn validate_config(
    old: &ChartConfig,
    next: &ChartConfig,
    source: &NativeQueryArtifact,
) -> Result<(), Error> {
    // Time-axis display extensions aren't part of these controls.
    if old.time_domain != next.time_domain
        || old.time_ticks != next.time_ticks
        || next.y_axes.len() > 128
        || next.color_scheme.is_empty()
        || next.color_scheme.len() > 64
        || next.color_scheme.chars().any(char::is_control)
    {
        return Err(Error::InvalidConfig);
    }
    let columns = source
        .columns
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    if next
        .x_axis
        .as_deref()
        .into_iter()
        .chain(next.group_by.as_deref())
        .any(|axis| !columns.contains(axis))
    {
        return Err(Error::InvalidConfig);
    }
    let mut axes = HashSet::new();
    if next
        .y_axes
        .iter()
        .any(|axis| !columns.contains(axis.as_str()) || !axes.insert(axis))
    {
        return Err(Error::InvalidConfig);
    }
    Ok(())
}

pub(super) fn update_config_json(
    raw: &str,
    old: &ChartConfig,
    config: &ChartConfig,
) -> Result<String, Error> {
    let mut fields = raw_fields(raw).map_err(|_| Error::Unavailable)?;
    let old = serde_json::to_value(old).map_err(|_| Error::InvalidConfig)?;
    let next = serde_json::to_value(config).map_err(|_| Error::InvalidConfig)?;
    let values = next.as_object().ok_or(Error::InvalidConfig)?;
    for key in [
        "chartType",
        "xAxis",
        "yAxes",
        "groupBy",
        "aggregation",
        "sortBy",
        "showLegend",
        "showGrid",
        "showValues",
        "colorScheme",
    ] {
        if old.get(key) != values.get(key) {
            let value = values.get(key).ok_or(Error::InvalidConfig)?;
            fields.insert(
                key.to_owned(),
                to_raw_value(value).map_err(|_| Error::InvalidConfig)?,
            );
        }
    }
    let next = serde_json::to_string(&fields).map_err(|_| Error::InvalidConfig)?;
    if next.len() > MAX_CONFIG {
        return Err(Error::InvalidConfig);
    }
    Ok(next)
}

// Keep each value opaque, but never allow two names to resolve ambiguously
// at a level where this operation selects or replaces a member.
pub(super) fn raw_fields(text: &str) -> Result<BTreeMap<String, Box<RawValue>>, serde_json::Error> {
    use serde::{
        de::{Error as _, MapAccess, Visitor},
        Deserializer,
    };
    struct RawFields;
    impl<'de> Visitor<'de> for RawFields {
        type Value = BTreeMap<String, Box<RawValue>>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an object with distinct fields")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut members: M) -> Result<Self::Value, M::Error> {
            let mut fields = BTreeMap::new();
            while let Some((key, value)) = members.next_entry()? {
                if fields.insert(key, value).is_some() {
                    return Err(M::Error::custom("duplicate member"));
                }
            }
            Ok(fields)
        }
    }
    let mut deserializer = serde_json::Deserializer::from_str(text);
    let fields = deserializer.deserialize_map(RawFields)?;
    deserializer.end()?;
    Ok(fields)
}

#[cfg(test)]
mod tests;
