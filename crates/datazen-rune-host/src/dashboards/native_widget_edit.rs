//! Local title editor. Keep exactly one opening lease per live editor; drop on cancel.
use super::{host_scope, DashboardDocument, FileDashboardStore, OrganizationScope};
use datazen_ui_api::native_dashboard_board_rename::Error as DiskError;
use datazen_ui_api::native_dashboard_widget_edit::{
    validate_title, Error, Outcome, Source, Target,
};
use sha2::{Digest, Sha256};
use std::fs::{File, Metadata};

pub(crate) struct TitleLease {
    pub(super) original: File,
    pub(super) metadata: Metadata,
    digest: [u8; 32],
    pub(crate) target: Target,
}

pub(super) fn error(e: DiskError) -> Error {
    match e {
        DiskError::CatalogChanged => Error::Stale,
        DiskError::PersistFailed => Error::PersistFailed,
        DiskError::Unavailable => Error::Unavailable,
        _ => Error::Refused,
    }
}

pub(super) fn exact(doc: &DashboardDocument, t: &Target) -> Result<usize, Error> {
    let i = doc
        .widgets
        .iter()
        .position(|w| {
            w.id == t.widget_id && w.dashboard_id == t.board_id && w.workflow_id == t.workflow_id
        })
        .ok_or(Error::Stale)?;
    let matches = match &t.source {
        Source::LegacyReport => false,
        Source::SavedSqlReport => {
            doc.widgets[i].view_mode == "chart"
                && !doc
                    .query_captures
                    .iter()
                    .any(|capture| capture.widget_id == t.widget_id)
                && !doc
                    .workflow_captures
                    .iter()
                    .any(|capture| capture.widget_id == t.widget_id)
                && !doc
                    .pending_query_reports
                    .iter()
                    .any(|recipe| recipe.widget_id == t.widget_id)
        }
        Source::Projection { .. } => {
            doc.widgets[i].view_mode == "table"
                && doc.widgets[i].enabled
                && doc.widgets[i].refresh_mode == "manual"
                && doc.widgets[i].refresh_sec.is_none()
        }
        Source::QueryChart { expected } => {
            doc.widgets[i].view_mode == "chart"
                && doc.query_captures.iter().any(|c| {
                    c.board_id == t.board_id
                        && c.widget_id == t.widget_id
                        && c.workflow_id == t.workflow_id
                        && super::native_chart_config::revision(&doc.widgets[i], c).as_ref()
                            == Some(expected)
                })
        }
        Source::WorkflowTable { run_id } => {
            doc.widgets[i].view_mode == "table"
                && doc.workflow_captures.iter().any(|c| {
                    c.board_id == t.board_id
                        && c.widget_id == t.widget_id
                        && c.workflow_id == t.workflow_id
                        && &c.run_id == run_id
                })
        }
    };
    matches.then_some(i).ok_or(Error::Stale)
}

pub(super) fn compare(lease: &TitleLease, raw: &[u8], meta: &Metadata) -> Result<(), Error> {
    let digest: [u8; 32] = Sha256::digest(raw).into();
    if digest != lease.digest || meta.permissions() != lease.metadata.permissions() {
        return Err(Error::Stale);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (meta.dev(), meta.ino()) != (lease.metadata.dev(), lease.metadata.ino()) {
            return Err(Error::Stale);
        }
    }
    Ok(())
}

impl FileDashboardStore {
    pub(crate) fn prepare_widget_title(
        &self,
        scope: &OrganizationScope,
        target: Target,
    ) -> Result<(TitleLease, String), Error> {
        if *scope != host_scope() || !self.known_board_shape {
            return Err(Error::Refused);
        }
        let doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&doc) {
            return Err(Error::Refused);
        }
        let i = exact(&doc, &target)?;
        let (original, raw, metadata) = self.rename_disk_snapshot(false).map_err(error)?;
        verified(&raw, &doc)?;
        Ok((
            TitleLease {
                original,
                metadata,
                digest: Sha256::digest(&raw).into(),
                target,
            },
            doc.widgets[i].title.clone(),
        ))
    }

    pub(crate) fn commit_widget_title(
        &self,
        scope: &OrganizationScope,
        lease: TitleLease,
        text: &str,
    ) -> Result<Outcome, Error> {
        self.commit_widget_title_checked(scope, lease, text, || true)
    }

    pub(crate) fn commit_widget_title_checked(
        &self,
        scope: &OrganizationScope,
        lease: TitleLease,
        text: &str,
        eligible: impl FnOnce() -> bool,
    ) -> Result<Outcome, Error> {
        if *scope != host_scope() || !self.known_board_shape {
            return Err(Error::Refused);
        }
        validate_title(text)?;
        let mut doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&doc) {
            return Err(Error::Refused);
        }
        let i = exact(&doc, &lease.target)?;
        let title = text.trim();
        let changed = title != doc.widgets[i].title;
        let (_held, raw, meta) = self.rename_disk_snapshot(changed).map_err(error)?;
        compare(&lease, &raw, &meta)?;
        verified(&raw, &doc)?;
        if !changed {
            return if eligible() {
                Ok(Outcome::Unchanged)
            } else {
                Err(Error::Stale)
            };
        }
        let updated = chrono::Utc::now().to_rfc3339();
        let disk = patched(&raw, i, &lease.target.widget_id, title, &updated)?;
        self.publish_checked_document(&lease.original, &raw, &lease.metadata, &disk, eligible)
            .map_err(error)?;
        doc.widgets[i].title = title.to_owned();
        doc.widgets[i].updated_at = updated;
        Ok(Outcome::Updated)
    }
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(crate) struct ReportLease {
    pub(super) original: File,
    pub(super) metadata: Metadata,
    pub(super) raw: Vec<u8>,
    pub(super) board: String,
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
impl FileDashboardStore {
    pub(crate) fn prepare_manual_report(
        &self,
        scope: &OrganizationScope,
        board: &str,
    ) -> Result<ReportLease, Error> {
        if *scope != host_scope() || !self.known_board_shape {
            return Err(Error::Refused);
        }
        let live = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&live)
            || !live.dashboards.iter().any(|b| b.id == board && b.enabled)
        {
            return Err(Error::Stale);
        }
        let (original, raw, metadata) = self.rename_disk_snapshot(false).map_err(error)?;
        verified(&raw, &live)?;
        Ok(ReportLease {
            original,
            metadata,
            raw,
            board: board.into(),
        })
    }

    pub(crate) fn commit_manual_report(
        &self,
        scope: &OrganizationScope,
        lease: ReportLease,
        workflow: &str,
        title: &str,
        still_eligible: impl FnOnce() -> bool,
    ) -> Result<String, Error> {
        if *scope != host_scope() || !self.known_board_shape {
            return Err(Error::Refused);
        }
        validate_title(title)?;
        let mut live = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&live) {
            return Err(Error::Stale);
        }
        let record = live
            .dashboards
            .iter()
            .find(|b| b.id == lease.board && b.enabled)
            .ok_or(Error::Stale)?;
        let mut rows: Vec<_> = live
            .widgets
            .iter()
            .filter(|w| w.dashboard_id == lease.board)
            .collect();
        rows.sort_by_key(|w| w.sort_order);
        let order = rows
            .last()
            .map_or(Some(0), |last| last.sort_order.checked_add(1))
            .ok_or(Error::Refused)?;
        let widgets = rows
            .into_iter()
            .map(super::dashboard_rules::widget_from_record)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| Error::Refused)?;
        if widgets.iter().any(|w| {
            w.layout
                .y
                .checked_add(w.layout.h)
                .and_then(|y| y.checked_add(4))
                .is_none()
        }) {
            return Err(Error::Refused);
        }
        let board = super::dashboard_rules::dashboard_from_record(record, widgets);
        let mut widget = super::visible_workflow_widget(
            &board,
            workflow,
            title.trim().into(),
            super::ViewMode::Table,
            None,
        );
        widget.chart_config = None;
        if live.widgets.iter().any(|w| w.id == widget.id) {
            return Err(Error::Refused);
        }
        verified(&lease.raw, &live)?;
        let row = super::dashboard_rules::widget_to_record(&widget, &board.id, order);
        let disk = append_widget(&lease.raw, &row)?;
        let mut next = live.clone();
        next.widgets.push(row);
        if !Self::catalog_is_valid(&next) {
            return Err(Error::Refused);
        }
        verified(disk.get().as_bytes(), &next)?;
        self.publish_checked_document(
            &lease.original,
            &lease.raw,
            &lease.metadata,
            &disk,
            still_eligible,
        )
        .map_err(error)?;
        *live = next;
        Ok(widget.id)
    }
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
fn append_widget(
    raw: &[u8],
    row: &super::WidgetRecord,
) -> Result<Box<serde_json::value::RawValue>, Error> {
    append_report_row(raw, "widgets", row)
}

pub(super) fn append_report_row(
    raw: &[u8],
    field: &str,
    row: &impl serde::Serialize,
) -> Result<Box<serde_json::value::RawValue>, Error> {
    use serde_json::value::RawValue;
    let text = std::str::from_utf8(raw).map_err(|_| Error::Refused)?;
    let env: std::collections::BTreeMap<String, &RawValue> =
        serde_json::from_str(text).map_err(|_| Error::Refused)?;
    let array = env.get(field).ok_or(Error::Refused)?.get();
    let inner = array
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or(Error::Refused)?;
    let start = (array.as_ptr() as usize)
        .checked_sub(text.as_ptr() as usize)
        .ok_or(Error::Refused)?;
    let close = start.checked_add(array.len() - 1).ok_or(Error::Refused)?;
    if text.as_bytes().get(close) != Some(&b']') {
        return Err(Error::Refused);
    }
    let item = serde_json::to_string(row).map_err(|_| Error::Refused)?;
    let mut out = text.to_owned();
    out.insert_str(
        close,
        &format!("{}{item}", if inner.trim().is_empty() { "" } else { "," }),
    );
    RawValue::from_string(out).map_err(|_| Error::Refused)
}

pub(super) fn verified(raw: &[u8], doc: &DashboardDocument) -> Result<(), Error> {
    // Reject duplicate members everywhere before deserializing a typed projection.
    if raw.len() > 4 * 1024 * 1024
        || !std::str::from_utf8(raw).is_ok_and(|s| super::known_dashboard_document(s, false))
    {
        return Err(Error::Refused);
    }
    let projected: DashboardDocument = serde_json::from_slice(raw).map_err(|_| Error::Refused)?;
    if serde_json::to_value(&projected).map_err(|_| Error::Refused)?
        != serde_json::to_value(doc).map_err(|_| Error::Refused)?
    {
        return Err(Error::Stale);
    }
    Ok(())
}

// Replace the two exact source spans, not the object or document serialization.
// All unowned number lexemes, escapes, future fields and whitespace survive.
pub(super) fn patched(
    raw: &[u8],
    i: usize,
    id: &str,
    title: &str,
    updated: &str,
) -> Result<Box<serde_json::value::RawValue>, Error> {
    use serde_json::value::RawValue;
    #[derive(serde::Deserialize)]
    struct Envelope<'a> {
        #[serde(borrow)]
        widgets: Vec<&'a RawValue>,
    }
    #[derive(serde::Deserialize)]
    struct Row<'a> {
        id: String,
        #[serde(borrow)]
        title: &'a RawValue,
        #[serde(borrow, rename = "updatedAt")]
        updated: &'a RawValue,
    }
    let text = std::str::from_utf8(raw).map_err(|_| Error::Refused)?;
    let env: Envelope = serde_json::from_str(text).map_err(|_| Error::Refused)?;
    let row: Row = serde_json::from_str(env.widgets.get(i).ok_or(Error::Stale)?.get())
        .map_err(|_| Error::Refused)?;
    if row.id != id {
        return Err(Error::Stale);
    }
    let range = |v: &RawValue| -> Result<std::ops::Range<usize>, Error> {
        let start = (v.get().as_ptr() as usize)
            .checked_sub(text.as_ptr() as usize)
            .ok_or(Error::Refused)?;
        let end = start.checked_add(v.get().len()).ok_or(Error::Refused)?;
        if text.get(start..end) != Some(v.get()) {
            return Err(Error::Refused);
        }
        Ok(start..end)
    };
    let mut replacements = [(range(row.title)?, title), (range(row.updated)?, updated)];
    replacements.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = text.to_owned();
    for (range, value) in replacements {
        out.replace_range(
            range,
            &serde_json::to_string(value).map_err(|_| Error::Refused)?,
        );
    }
    RawValue::from_string(out).map_err(|_| Error::Refused)
}

#[cfg(test)]
mod tests;
pub(super) struct UniqueJson(pub(super) serde_json::Value);

impl<'de> serde::Deserialize<'de> for UniqueJson {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{Error, MapAccess, SeqAccess, Visitor};
        use serde_json::Value;

        struct UniqueVisitor;
        impl<'de> Visitor<'de> for UniqueVisitor {
            type Value = UniqueJson;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON with unique object fields")
            }
            fn visit_unit<E: Error>(self) -> Result<UniqueJson, E> {
                Ok(UniqueJson(Value::Null))
            }
            fn visit_bool<E: Error>(self, value: bool) -> Result<UniqueJson, E> {
                Ok(UniqueJson(Value::Bool(value)))
            }
            fn visit_u64<E: Error>(self, value: u64) -> Result<UniqueJson, E> {
                Ok(UniqueJson(value.into()))
            }
            fn visit_i64<E: Error>(self, value: i64) -> Result<UniqueJson, E> {
                Ok(UniqueJson(value.into()))
            }
            fn visit_f64<E: Error>(self, value: f64) -> Result<UniqueJson, E> {
                serde_json::Number::from_f64(value)
                    .map(|n| UniqueJson(Value::Number(n)))
                    .ok_or_else(|| E::custom("invalid JSON number"))
            }
            fn visit_str<E: Error>(self, value: &str) -> Result<UniqueJson, E> {
                Ok(UniqueJson(Value::String(value.to_owned())))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<UniqueJson, A::Error> {
                let mut values = Vec::new();
                while let Some(UniqueJson(value)) = sequence.next_element()? {
                    values.push(value);
                }
                Ok(UniqueJson(Value::Array(values)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<UniqueJson, A::Error> {
                let mut values = serde_json::Map::new();
                while let Some(key) = object.next_key::<String>()? {
                    if values.contains_key(&key) {
                        return Err(A::Error::custom("duplicate JSON object field"));
                    }
                    let UniqueJson(value) = object.next_value()?;
                    values.insert(key, value);
                }
                Ok(UniqueJson(Value::Object(values)))
            }
        }
        d.deserialize_any(UniqueVisitor)
    }
}

#[cfg(test)]
mod store_tests;
