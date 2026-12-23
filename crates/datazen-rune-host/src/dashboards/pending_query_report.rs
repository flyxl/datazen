//! A pending SQL recipe is configuration, not a capture or a Workflow.
//! Saving this record cannot schedule work or populate any execution history.
const MAX_SQL_BYTES: usize = 4096;
use datazen_ui_api::native_dashboard_workflow_widget::ProjectionPresentation;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SavedPresentation {
    revision: String,
    choices: ProjectionPresentation,
}

fn uuid_v4_string(s: &str) -> bool {
    uuid::Uuid::parse_str(s).is_ok_and(|u| u.get_version_num() == 4 && u.to_string() == s)
}

fn valid_saved_presentation(p: &SavedPresentation) -> bool {
    let valid_name = |s: &str| {
        !s.is_empty()
            && s.len() <= 255
            && (s.as_bytes()[0].is_ascii_alphabetic() || s.starts_with('_'))
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    uuid_v4_string(&p.revision)
        && !p.choices.y_axes.is_empty()
        && p.choices.y_axes.len() <= 8
        && p.choices.x_axis.as_deref().is_none_or(valid_name)
        && p.choices.y_axes.iter().enumerate().all(|(i, name)| {
            valid_name(name) && p.choices.y_axes[..i].iter().all(|old| old != name)
        })
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Recipe {
    version: u32,
    pub(super) board_id: String,
    pub(super) board_birth: String,
    pub(super) widget_id: String,
    pub(super) recipe_id: String,
    revision: String,
    connection: String,
    profile_binding: String,
    sql: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    presentation: Option<SavedPresentation>,
}
impl Recipe {
    pub(super) fn connection_id(&self) -> &str {
        &self.connection
    }
    pub(super) fn structurally_valid(&self) -> bool {
        self.version == 1
            && uuid_v4_string(&self.recipe_id)
            && uuid_v4_string(&self.revision)
            && uuid_v4_string(&self.widget_id)
            && !self.connection.is_empty()
            && self.connection.len() <= 256
            && self.profile_binding.len() == 64
            && self.profile_binding.bytes().all(|b| b.is_ascii_hexdigit())
            && chrono::DateTime::parse_from_rfc3339(&self.board_birth).is_ok()
            && valid_sql_shape(&self.sql)
            && self
                .presentation
                .as_ref()
                .is_none_or(valid_saved_presentation)
    }
}
pub(crate) fn valid_sql_shape(sql: &str) -> bool {
    sql.len() <= MAX_SQL_BYTES
        && !sql.trim().is_empty()
        && !sql
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(crate) fn projection_binding(
    profile: [u8; 32],
    main: &str,
    connection: &str,
    sql: &str,
) -> Option<String> {
    use sha2::{Digest, Sha256};
    if !valid_sql_shape(sql) {
        return None;
    }
    super::workflow_projection_recipe::parse_pending(sql)?;
    let mut hash = Sha256::new();
    hash.update(b"datazen-pending-guarded-query-v1");
    hash.update(profile);
    for part in [main, connection, sql] {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    Some(format!("{:x}", hash.finalize()))
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
impl super::FileDashboardStore {
    pub(super) fn pending_projection(
        &self,
        board: &str,
        widget: &str,
        recipe: &str,
        profile: [u8; 32],
        main: &str,
    ) -> Option<([u8; 32], [u8; 32], String, String)> {
        use sha2::{Digest, Sha256};
        let doc = self.state.lock().ok()?;
        if !self.known_board_shape || !Self::catalog_is_valid(&doc) {
            return None;
        }
        let row = doc
            .pending_query_reports
            .iter()
            .find(|r| r.board_id == board && r.widget_id == widget && r.recipe_id == recipe)?;
        let (_, raw, _) = self.rename_disk_snapshot(false).ok()?;
        super::native_widget_edit::verified(&raw, &doc).ok()?;
        doc.dashboards.iter().find(|b| b.id == board && b.enabled)?;
        let widget_row = doc.widgets.iter().find(|w| w.id == widget && w.enabled)?;
        chrono::DateTime::parse_from_rfc3339(&widget_row.created_at).ok()?;
        if projection_binding(profile, main, &row.connection, &row.sql).as_deref()
            != Some(row.profile_binding.as_str())
        {
            return None;
        }
        let birth = serde_json::to_vec(&(
            "datazen-pending-sql-report-birth-v1",
            board,
            &row.board_birth,
            widget,
            &widget_row.created_at,
            recipe,
        ))
        .ok()?;
        let revision = serde_json::to_vec(&(
            "datazen-pending-sql-report-revision-v1",
            &row.revision,
            &row.sql,
            &row.profile_binding,
        ))
        .ok()?;
        Some((
            Sha256::digest(birth).into(),
            Sha256::digest(revision).into(),
            row.connection.clone(),
            row.sql.clone(),
        ))
    }
}

#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
mod author {
    use super::*;
    use crate::dashboards::{
        dashboard_rules, host_scope,
        native_widget_edit::{append_report_row, error, patched, verified, ReportLease},
        visible_workflow_widget, FileDashboardStore, ViewMode,
    };
    use datazen_ui_api::native_dashboard_widget_edit::{validate_title, Error, PendingTarget};
    use serde_json::value::RawValue;

    fn compatible(choices: &ProjectionPresentation, sql: &str) -> bool {
        let Some(projection) = super::super::workflow_projection_recipe::parse_pending(sql) else {
            return false;
        };
        let contains =
            |field: &str| projection.column == field || projection.additional.contains(&field);
        choices.x_axis.as_deref().is_none_or(contains)
            && choices.y_axes.iter().all(|field| contains(field))
    }

    pub(crate) struct PendingPresentationLease {
        disk: ReportLease,
        target: PendingTarget,
        recipe: String,
        recipe_revision: String,
        pub(crate) presentation_revision: Option<String>,
    }

    pub(crate) struct PendingLease {
        disk: ReportLease,
        pub(crate) original: Option<(String, String)>, // SQL, profile binding; never a capture.
        target: PendingTarget,
    }

    impl FileDashboardStore {
        pub(crate) fn prepare_pending_query(
            &self,
            target: PendingTarget,
        ) -> Result<(PendingLease, String, String), Error> {
            let disk = self.prepare_manual_report(&host_scope(), &target.board)?;
            let live = self.state.lock().map_err(|_| Error::Unavailable)?;
            verified(&disk.raw, &live)?;
            let (title, sql, original) = if let Some(wid) = &target.widget {
                let row = live
                    .widgets
                    .iter()
                    .find(|w| w.id == *wid && w.dashboard_id == target.board && w.enabled)
                    .ok_or(Error::Stale)?;
                let recipe = live
                    .pending_query_reports
                    .iter()
                    .find(|r| {
                        r.widget_id == *wid
                            && r.board_id == target.board
                            && r.recipe_id == row.workflow_id
                    })
                    .ok_or(Error::Stale)?;
                (
                    row.title.clone(),
                    recipe.sql.clone(),
                    Some((recipe.sql.clone(), recipe.profile_binding.clone())),
                )
            } else {
                (String::new(), String::new(), None)
            };
            Ok((
                PendingLease {
                    disk,
                    original,
                    target,
                },
                title,
                sql,
            ))
        }

        pub(crate) fn prepare_pending_presentation(
            &self,
            board: &str,
            widget: &str,
            recipe: &str,
        ) -> Result<(PendingPresentationLease, Option<ProjectionPresentation>), Error> {
            let disk = self.prepare_manual_report(&host_scope(), board)?;
            let doc = self.state.lock().map_err(|_| Error::Unavailable)?;
            verified(&disk.raw, &doc)?;
            let item = doc
                .pending_query_reports
                .iter()
                .find(|r| r.board_id == board && r.widget_id == widget && r.recipe_id == recipe)
                .ok_or(Error::Stale)?;
            doc.widgets
                .iter()
                .find(|w| {
                    w.dashboard_id == board
                        && w.id == widget
                        && w.enabled
                        && w.workflow_id == recipe
                })
                .ok_or(Error::Stale)?;
            let stored = item
                .presentation
                .as_ref()
                .filter(|p| compatible(&p.choices, &item.sql));
            Ok((
                PendingPresentationLease {
                    disk,
                    target: PendingTarget {
                        board: board.into(),
                        widget: Some(widget.into()),
                    },
                    recipe: item.recipe_id.clone(),
                    recipe_revision: item.revision.clone(),
                    presentation_revision: item.presentation.as_ref().map(|p| p.revision.clone()),
                },
                stored.map(|p| p.choices.clone()),
            ))
        }

        pub(crate) fn commit_pending_presentation(
            &self,
            lease: PendingPresentationLease,
            choices: ProjectionPresentation,
            eligible: impl FnOnce() -> bool,
        ) -> Result<bool, Error> {
            let wid = lease.target.widget.ok_or(Error::Stale)?;
            let mut doc = self.state.lock().map_err(|_| Error::Unavailable)?;
            if !self.known_board_shape || !Self::catalog_is_valid(&doc) {
                return Err(Error::Refused);
            }
            verified(&lease.disk.raw, &doc)?;
            doc.dashboards
                .iter()
                .find(|b| b.id == lease.target.board && b.enabled)
                .ok_or(Error::Stale)?;
            doc.widgets
                .iter()
                .find(|w| {
                    w.dashboard_id == lease.target.board
                        && w.id == wid
                        && w.enabled
                        && w.workflow_id == lease.recipe
                })
                .ok_or(Error::Stale)?;
            let index = doc
                .pending_query_reports
                .iter()
                .position(|r| {
                    r.board_id == lease.target.board
                        && r.widget_id == wid
                        && r.recipe_id == lease.recipe
                        && r.revision == lease.recipe_revision
                        && r.presentation.as_ref().map(|p| &p.revision)
                            == lease.presentation_revision.as_ref()
                })
                .ok_or(Error::Stale)?;
            let stored = SavedPresentation {
                revision: uuid::Uuid::new_v4().to_string(),
                choices,
            };
            let existing = &doc.pending_query_reports[index];
            if !valid_saved_presentation(&stored) || !compatible(&stored.choices, &existing.sql) {
                return Err(Error::Refused);
            }
            if existing
                .presentation
                .as_ref()
                .is_some_and(|p| p.choices == stored.choices)
            {
                use std::os::unix::fs::MetadataExt;
                let (_, current, meta) = self.rename_disk_snapshot(false).map_err(error)?;
                let expected = &lease.disk.metadata;
                if current != lease.disk.raw
                    || (meta.dev(), meta.ino(), meta.mode())
                        != (expected.dev(), expected.ino(), expected.mode())
                    || !eligible()
                {
                    return Err(Error::Stale);
                }
                return Ok(false);
            }
            let mut next = doc.clone();
            let disk = patch_presentation(&lease.disk.raw, index, &stored)?;
            next.pending_query_reports[index].presentation = Some(stored);
            if !Self::catalog_is_valid(&next) {
                return Err(Error::Refused);
            }
            verified(disk.get().as_bytes(), &next)?;
            self.publish_checked_document(
                &lease.disk.original,
                &lease.disk.raw,
                &lease.disk.metadata,
                &disk,
                eligible,
            )
            .map_err(error)?;
            *doc = next;
            Ok(true)
        }

        pub(crate) fn commit_pending_query(
            &self,
            lease: PendingLease,
            connection: &str,
            profile_binding: &str,
            title: &str,
            sql: &str,
            eligible: impl FnOnce() -> bool,
        ) -> Result<String, Error> {
            validate_title(title)?;
            if !valid_sql_shape(sql) {
                return Err(Error::Refused);
            }
            let target = lease.target;
            let lease = lease.disk;
            let mut doc = self.state.lock().map_err(|_| Error::Unavailable)?;
            if !self.known_board_shape || !Self::catalog_is_valid(&doc) {
                return Err(Error::Refused);
            }
            verified(&lease.raw, &doc)?;
            let board = doc
                .dashboards
                .iter()
                .find(|b| b.id == target.board && b.enabled)
                .ok_or(Error::Stale)?;
            let mut next = doc.clone();
            let (widget_id, disk) = if let Some(wid) = target.widget {
                let i = next
                    .widgets
                    .iter()
                    .position(|w| w.id == wid && w.dashboard_id == board.id && w.enabled)
                    .ok_or(Error::Stale)?;
                let recipe_index = next
                    .pending_query_reports
                    .iter()
                    .position(|r| {
                        r.widget_id == wid
                            && r.board_id == board.id
                            && r.recipe_id == next.widgets[i].workflow_id
                            && r.connection == connection
                    })
                    .ok_or(Error::Stale)?;
                let row = &mut next.widgets[i];
                let recipe = &mut next.pending_query_reports[recipe_index];
                // A no-op still checks physical disk against the opening
                // lease. No publish or revision change.
                if row.title == title.trim()
                    && recipe.sql == sql
                    && recipe.profile_binding == profile_binding
                {
                    let (_, current, m) = self.rename_disk_snapshot(false).map_err(error)?;
                    use std::os::unix::fs::MetadataExt;
                    if current != lease.raw
                        || (m.dev(), m.ino(), m.mode())
                            != (
                                lease.metadata.dev(),
                                lease.metadata.ino(),
                                lease.metadata.mode(),
                            )
                        || !eligible()
                    {
                        return Err(Error::Stale);
                    }
                    return Ok(wid);
                }
                if recipe.sql != sql || recipe.profile_binding != profile_binding {
                    if recipe
                        .presentation
                        .as_ref()
                        .is_some_and(|p| !compatible(&p.choices, sql))
                    {
                        recipe.presentation = None;
                    }
                    recipe.revision = uuid::Uuid::new_v4().to_string();
                    recipe.profile_binding = profile_binding.to_owned();
                    recipe.sql = sql.to_owned();
                }
                row.title = title.trim().to_owned();
                row.updated_at = chrono::Utc::now().to_rfc3339();
                let disk = patched(&lease.raw, i, &wid, &row.title, &row.updated_at)?;
                (wid, replace_recipe(disk.get(), recipe_index, recipe)?)
            } else {
                let mut rows: Vec<_> = doc
                    .widgets
                    .iter()
                    .filter(|w| w.dashboard_id == board.id)
                    .collect();
                rows.sort_by_key(|w| w.sort_order);
                let order = rows
                    .last()
                    .map_or(Some(0), |r| r.sort_order.checked_add(1))
                    .ok_or(Error::Refused)?;
                let widgets = rows
                    .into_iter()
                    .map(dashboard_rules::widget_from_record)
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
                let board = dashboard_rules::dashboard_from_record(board, widgets);
                let recipe_id = uuid::Uuid::new_v4().to_string();
                let mut widget = visible_workflow_widget(
                    &board,
                    &recipe_id,
                    title.trim().into(),
                    ViewMode::Table,
                    None,
                );
                widget.chart_config = None;
                let row = dashboard_rules::widget_to_record(&widget, &board.id, order);
                let recipe = Recipe {
                    version: 1,
                    board_id: board.id,
                    board_birth: board.created_at,
                    widget_id: widget.id.clone(),
                    recipe_id,
                    revision: uuid::Uuid::new_v4().to_string(),
                    connection: connection.into(),
                    profile_binding: profile_binding.into(),
                    sql: sql.into(),
                    presentation: None,
                };
                let disk = append_report_row(&lease.raw, "widgets", &row)?;
                let disk =
                    if next.pending_query_reports.is_empty() && !has_pending_field(disk.get())? {
                        append_first_recipe(disk.get(), &recipe)?
                    } else {
                        append_report_row(disk.get().as_bytes(), "pending_query_reports", &recipe)?
                    };
                next.widgets.push(row);
                next.pending_query_reports.push(recipe);
                (widget.id, disk)
            };
            if !Self::catalog_is_valid(&next) {
                return Err(Error::Refused);
            }
            verified(disk.get().as_bytes(), &next)?;
            self.publish_checked_document(
                &lease.original,
                &lease.raw,
                &lease.metadata,
                &disk,
                eligible,
            )
            .map_err(error)?;
            *doc = next;
            Ok(widget_id)
        }
    }

    fn has_pending_field(raw: &str) -> Result<bool, Error> {
        let fields: std::collections::BTreeMap<String, &RawValue> =
            serde_json::from_str(raw).map_err(|_| Error::Refused)?;
        Ok(fields.contains_key("pending_query_reports"))
    }

    fn append_first_recipe(raw: &str, recipe: &Recipe) -> Result<Box<RawValue>, Error> {
        let end = raw.trim_end().len().checked_sub(1).ok_or(Error::Refused)?;
        if raw.as_bytes().get(end) != Some(&b'}') {
            return Err(Error::Refused);
        }
        let row = serde_json::to_string(recipe).map_err(|_| Error::Refused)?;
        let mut out = raw.to_owned();
        out.insert_str(end, &format!(",\"pending_query_reports\":[{row}]"));
        RawValue::from_string(out).map_err(|_| Error::Refused)
    }

    fn patch_presentation(
        raw: &[u8],
        index: usize,
        presentation: &SavedPresentation,
    ) -> Result<Box<RawValue>, Error> {
        #[derive(serde::Deserialize)]
        struct Envelope<'a> {
            #[serde(borrow)]
            pending_query_reports: Vec<&'a RawValue>,
        }
        let source = std::str::from_utf8(raw).map_err(|_| Error::Refused)?;
        let env: Envelope = serde_json::from_str(source).map_err(|_| Error::Refused)?;
        let item = env
            .pending_query_reports
            .get(index)
            .ok_or(Error::Stale)?
            .get();
        let fields: std::collections::BTreeMap<String, &RawValue> =
            serde_json::from_str(item).map_err(|_| Error::Refused)?;
        let start = (item.as_ptr() as usize)
            .checked_sub(source.as_ptr() as usize)
            .ok_or(Error::Refused)?;
        let json = serde_json::to_string(presentation).map_err(|_| Error::Refused)?;
        let mut output = source.to_owned();
        if let Some(old) = fields.get("presentation") {
            let old = old.get();
            let start = (old.as_ptr() as usize)
                .checked_sub(source.as_ptr() as usize)
                .ok_or(Error::Refused)?;
            let end = start.checked_add(old.len()).ok_or(Error::Refused)?;
            if source.get(start..end) != Some(old) {
                return Err(Error::Refused);
            }
            output.replace_range(start..end, &json);
        } else {
            let end = start
                .checked_add(item.trim_end().len().checked_sub(1).ok_or(Error::Refused)?)
                .ok_or(Error::Refused)?;
            if source.as_bytes().get(end) != Some(&b'}') {
                return Err(Error::Refused);
            }
            output.insert_str(end, &format!(",\"presentation\":{json}"));
        }
        RawValue::from_string(output).map_err(|_| Error::Refused)
    }

    fn replace_recipe(raw: &str, index: usize, recipe: &Recipe) -> Result<Box<RawValue>, Error> {
        #[derive(serde::Deserialize)]
        struct Envelope<'a> {
            #[serde(borrow)]
            pending_query_reports: Vec<&'a RawValue>,
        }
        let env: Envelope = serde_json::from_str(raw).map_err(|_| Error::Refused)?;
        let row = env
            .pending_query_reports
            .get(index)
            .ok_or(Error::Stale)?
            .get();
        let start = (row.as_ptr() as usize)
            .checked_sub(raw.as_ptr() as usize)
            .ok_or(Error::Refused)?;
        let end = start.checked_add(row.len()).ok_or(Error::Refused)?;
        if raw.get(start..end) != Some(row) {
            return Err(Error::Refused);
        }
        let mut out = raw.to_owned();
        out.replace_range(
            start..end,
            &serde_json::to_string(recipe).map_err(|_| Error::Refused)?,
        );
        RawValue::from_string(out).map_err(|_| Error::Refused)
    }
}
#[cfg(all(target_os = "linux", feature = "native-workflow-widget-run"))]
pub(crate) use author::PendingLease;

#[cfg(all(test, target_os = "linux", feature = "native-workflow-widget-run"))]
mod tests {
    use super::*;
    use crate::dashboards::{
        dashboard_rules, empty_dashboard, host_scope, DashboardDocument, FileDashboardStore,
        FileWorkflowStore,
    };
    use datazen::dashboard::domain::repository::DashboardRepository;
    use datazen_ui_api::{
        native_dashboard_widget_edit::{Error, PendingTarget},
        NativeDashboardWidgetSource,
    };
    use std::fs;

    #[test]
    fn pending_presentation_uses_guarded_exact_revision_and_does_not_rebind_results() {
        use datazen_ui_api::native_dashboard_workflow_widget::ProjectionDisplay;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let original = DashboardDocument {
            dashboards: vec![dashboard_rules::dashboard_to_record(&empty_dashboard(
                "board", "Fixture",
            ))],
            ..DashboardDocument::default()
        };
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        let store = FileDashboardStore::open(&path).unwrap();
        let sql = r#"SELECT "id","amount","fee" FROM main."customers" ORDER BY "id" ASC LIMIT 2"#;
        let profile = [42; 32];
        let binding = projection_binding(profile, "exact", "conn", sql).unwrap();
        let draft = store
            .prepare_pending_query(PendingTarget {
                board: "board".into(),
                widget: None,
            })
            .unwrap()
            .0;
        let widget = store
            .commit_pending_query(draft, "conn", &binding, "Report", sql, || true)
            .unwrap();
        let bytes = fs::read(&path).unwrap();
        let doc: DashboardDocument = serde_json::from_slice(&bytes).unwrap();
        let recipe = doc.pending_query_reports[0].recipe_id.clone();
        let before = store
            .pending_projection("board", &widget, &recipe, profile, "exact")
            .unwrap();
        let open = || {
            store
                .prepare_pending_presentation("board", &widget, &recipe)
                .unwrap()
        };
        let chart = ProjectionPresentation {
            display: ProjectionDisplay::Chart,
            x_axis: Some("id".into()),
            y_axes: vec!["fee".into(), "amount".into()],
        };
        let (stale, first) = open();
        assert!(first.is_none());
        let refused = ProjectionPresentation {
            y_axes: vec!["fake".into()],
            ..chart.clone()
        };
        assert_eq!(
            store.commit_pending_presentation(open().0, refused, || true),
            Err(Error::Refused)
        );
        assert_eq!(
            store.commit_pending_presentation(open().0, chart.clone(), || false),
            Err(Error::Stale)
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(
            store.commit_pending_presentation(open().0, chart.clone(), || true),
            Ok(true)
        );
        let saved = fs::read(&path).unwrap();
        assert_eq!(
            store.pending_projection("board", &widget, &recipe, profile, "exact"),
            Some(before.clone())
        );
        assert_eq!(
            store.commit_pending_presentation(stale, chart.clone(), || true),
            Err(Error::Stale)
        );
        assert_eq!(
            store.commit_pending_presentation(open().0, chart.clone(), || true),
            Ok(false)
        );
        assert_eq!(fs::read(&path).unwrap(), saved);
        let reopened = FileDashboardStore::open(&path).unwrap();
        assert_eq!(
            reopened
                .prepare_pending_presentation("board", &widget, &recipe)
                .unwrap()
                .1,
            Some(chart.clone())
        );
        let edit = || {
            store
                .prepare_pending_query(PendingTarget {
                    board: "board".into(),
                    widget: Some(widget.clone()),
                })
                .unwrap()
                .0
        };
        let compatible = sql.replace("LIMIT 2", "LIMIT 1");
        let next = projection_binding(profile, "exact", "conn", &compatible).unwrap();
        assert_eq!(
            store.commit_pending_query(edit(), "conn", &next, "Report", &compatible, || true),
            Ok(widget.clone())
        );
        assert_eq!(open().1, Some(chart));
        assert_ne!(
            store.pending_projection("board", &widget, &recipe, profile, "exact"),
            Some(before)
        );
        let incompatible = compatible.replace(",\"amount\"", "");
        let narrowed = projection_binding(profile, "exact", "conn", &incompatible).unwrap();
        assert_eq!(
            store.commit_pending_query(edit(), "conn", &narrowed, "Report", &incompatible, || true),
            Ok(widget.clone())
        );
        assert!(open().1.is_none());
        assert!(!fs::read_dir(root.path()).unwrap().flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("workflow-widget-run-")
        }));
    }

    #[test]
    fn pending_save_edit_and_legacy_calls_never_fabricate_or_inherit_capture() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("dashboards.json");
        let wpath = root.path().join("workflows.json");
        fs::write(&wpath, b"[]").unwrap();
        let board = dashboard_rules::dashboard_to_record(&empty_dashboard("board", "Fixture"));
        let original = DashboardDocument {
            dashboards: vec![board.clone()],
            ..DashboardDocument::default()
        };
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        let store = FileDashboardStore::open(&path).unwrap();
        let open_new = || {
            store
                .prepare_pending_query(PendingTarget {
                    board: "board".into(),
                    widget: None,
                })
                .unwrap()
                .0
        };
        let unmodified = fs::read(&path).unwrap();
        drop(open_new());
        assert_eq!(fs::read(&path).unwrap(), unmodified);
        assert_eq!(
            store.commit_pending_query(
                open_new(),
                "conn",
                &"a".repeat(64),
                "Draft",
                "SELECT 1",
                || false
            ),
            Err(Error::Stale)
        );
        assert_eq!(fs::read(&path).unwrap(), unmodified);
        let id = store
            .commit_pending_query(
                open_new(),
                "conn",
                &"a".repeat(64),
                "Draft",
                "SELECT 1",
                || true,
            )
            .unwrap();
        let saved = fs::read(&path).unwrap();
        let original_revision = {
            let doc: DashboardDocument = serde_json::from_slice(&saved).unwrap();
            assert!(doc.query_captures.is_empty() && doc.workflow_captures.is_empty());
            doc.pending_query_reports[0].revision.clone()
        };
        let owner = FileWorkflowStore::open(&wpath).unwrap();
        let read = store
            .read_native_dashboard(&owner, "board")
            .unwrap()
            .unwrap();
        assert_eq!(
            read.widgets[0].source,
            NativeDashboardWidgetSource::PendingQueryReport
        );
        assert!(read.widgets[0].captured_run_id.is_none());
        assert!(store
            .query_run_scope("board", &id, &read.widgets[0].workflow_id)
            .is_none());
        let open_edit = || {
            store
                .prepare_pending_query(PendingTarget {
                    board: "board".into(),
                    widget: Some(id.clone()),
                })
                .unwrap()
                .0
        };
        assert_eq!(
            store.commit_pending_query(
                open_edit(),
                "conn",
                &"a".repeat(64),
                "Draft",
                "SELECT 1",
                || true
            ),
            Ok(id.clone())
        );
        assert_eq!(fs::read(&path).unwrap(), saved);
        let stale = open_edit();
        assert_eq!(
            store.commit_pending_query(
                open_edit(),
                "conn",
                &"b".repeat(64),
                "Draft",
                "SELECT 2",
                || true
            ),
            Ok(id.clone())
        );
        assert_eq!(
            store.commit_pending_query(stale, "conn", &"a".repeat(64), "Old", "SELECT 1", || true),
            Err(Error::Stale)
        );
        let updated = fs::read(&path).unwrap();
        let parsed: DashboardDocument = serde_json::from_slice(&updated).unwrap();
        let new = &parsed.pending_query_reports[0];
        assert_ne!(new.revision, original_revision);
        assert_eq!(new.sql, "SELECT 2");
        assert!(parsed.query_captures.is_empty() && parsed.workflow_captures.is_empty());
        let mut bad = parsed.widgets[0].clone();
        bad.workflow_id = "unrelated existing capture".into();
        assert!(store.upsert_widget_row(&host_scope(), &bad).is_err());
        assert_eq!(fs::read(&path).unwrap(), updated);
        let mut harmless = board.clone();
        harmless.name = "updated board title".into();
        store
            .upsert_dashboard_row(&host_scope(), &harmless)
            .unwrap();
        let reopened = FileDashboardStore::open(&path).unwrap();
        assert_eq!(
            reopened
                .read_native_dashboard(&owner, "board")
                .unwrap()
                .unwrap()
                .widgets[0]
                .source,
            NativeDashboardWidgetSource::PendingQueryReport
        );
        assert_eq!(
            reopened
                .prepare_pending_query(PendingTarget {
                    board: "board".into(),
                    widget: Some(id)
                })
                .unwrap()
                .2,
            "SELECT 2"
        );
        assert_eq!(fs::read(&wpath).unwrap(), b"[]");
    }
}
