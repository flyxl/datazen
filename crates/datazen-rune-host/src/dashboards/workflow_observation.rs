//! Read-only snapshot for a future workflow picker. A matching receipt
//! observes the past; it is not permission to edit/delete a definition.
use super::workflow_transaction_lock::{self, Intent};
use super::{
    known_dashboard_document, DashboardDocument, FileDashboardStore, WorkflowDefinitionRecord,
    WorkflowVisibility,
};
use crate::startup_diagnostics_consent::ProfileAnchor;
use rustix::fs::{openat, Mode, OFlags};
use std::collections::HashSet;
use std::{
    fs::{File, Metadata},
    io::Read,
    os::unix::fs::MetadataExt,
    path::Path,
};

#[derive(Clone, Copy)]
enum Leaf {
    Workflows,
    Dashboards,
}

impl Leaf {
    fn name(self) -> &'static str {
        match self {
            Self::Workflows => "workflows.json",
            Self::Dashboards => "dashboards.json",
        }
    }
}
const LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Unavailable,
    Missing,
    Changed,
    Oversize,
    Invalid,
    DuplicateId,
}

#[derive(Debug, PartialEq, Eq)]
struct Stamp(u64, u64, u64, i64, i64, i64, i64);

fn stamp(m: &Metadata) -> Stamp {
    Stamp(
        m.dev(),
        m.ino(),
        m.len(),
        m.ctime(),
        m.ctime_nsec(),
        m.mtime(),
        m.mtime_nsec(),
    )
}

#[derive(PartialEq, Eq)]
pub(super) struct Revision {
    root: (u64, u64),
    leaf: Stamp,
    bytes: Vec<u8>,
}
pub(super) struct UnknownOriginRow {
    pub(super) id: String,
    pub(super) title: String,
}
pub(super) struct Observation {
    pub(super) rows: Vec<UnknownOriginRow>,
    pub(super) revision: Revision,
}

fn open(root: &File, leaf: Leaf) -> Result<File, Error> {
    let fd = openat(
        root,
        leaf.name(),
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(|e| {
        if e == rustix::io::Errno::NOENT {
            Error::Missing
        } else {
            Error::Unavailable
        }
    })?;
    let file = File::from(fd);
    let m = file.metadata().map_err(|_| Error::Unavailable)?;
    if !m.is_file()
        || m.nlink() != 1
        || m.mode() & 0o022 != 0
        || m.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(Error::Unavailable);
    }
    Ok(file)
}

fn receipt(root: &File, leaf: Leaf) -> Result<Revision, Error> {
    let dir = root.metadata().map_err(|_| Error::Unavailable)?;
    let mut file = open(root, leaf)?;
    let meta = |f: &File| {
        f.metadata()
            .map(|m| stamp(&m))
            .map_err(|_| Error::Unavailable)
    };
    let before = meta(&file)?;
    if before.2 > LIMIT {
        return Err(Error::Oversize);
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Unavailable)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::Oversize);
    }
    if bytes.len() as u64 != before.2
        || meta(&file)? != before
        || meta(&open(root, leaf).map_err(on_disappearance)?)? != before
    {
        return Err(Error::Changed);
    }
    Ok(Revision {
        root: (dir.dev(), dir.ino()),
        leaf: before,
        bytes,
    })
}

fn current(anchor: &ProfileAnchor, data_dir: &Path) -> Result<Revision, Error> {
    if !anchor.app_root_matches(data_dir) {
        return Err(Error::Unavailable);
    }
    let root = anchor.try_clone_current_root().ok_or(Error::Unavailable)?;
    let r = receipt(&root, Leaf::Workflows)?;
    anchor.try_clone_current_root().ok_or(Error::Changed)?;
    Ok(r)
}

pub(super) fn observe(anchor: &ProfileAnchor, data_dir: &Path) -> Result<Observation, Error> {
    let revision = current(anchor, data_dir)?;
    let rows = parse(&revision.bytes)?;
    Ok(Observation { rows, revision })
}

fn parse(bytes: &[u8]) -> Result<Vec<UnknownOriginRow>, Error> {
    let records: Vec<WorkflowDefinitionRecord> =
        serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
    let mut seen = HashSet::new();
    if records
        .iter()
        .any(|record| !seen.insert(record.id.as_str()))
    {
        return Err(Error::DuplicateId);
    }
    Ok(records
        .into_iter()
        .filter(|record| record.visibility == WorkflowVisibility::User)
        .map(|record| UnknownOriginRow {
            id: record.id,
            title: record.name,
        })
        .collect())
}

/// An exact disk-backed saved-record observation, not an edit or execution lease.
pub(super) struct SavedWorkflowSnapshot {
    pub(super) record: WorkflowDefinitionRecord,
    pub(super) content_revision: [u8; 32],
}

pub(super) fn observe_saved_workflow(
    anchor: &ProfileAnchor,
    data_dir: &Path,
    selected_id: &str,
    cached: &WorkflowDefinitionRecord,
) -> Result<SavedWorkflowSnapshot, Error> {
    let observed = current(anchor, data_dir)?;
    select_saved_workflow(&observed.bytes, selected_id, cached)
}

pub(super) fn observe_hidden_dashboard_workflow(
    anchor: &ProfileAnchor,
    data_dir: &Path,
    cached: &WorkflowDefinitionRecord,
) -> Result<SavedWorkflowSnapshot, Error> {
    let observed = current(anchor, data_dir)?;
    select_workflow_kind(
        &observed.bytes,
        &cached.id,
        cached,
        WorkflowVisibility::DashboardHidden,
    )
}

fn select_saved_workflow(
    bytes: &[u8],
    selected_id: &str,
    cached: &WorkflowDefinitionRecord,
) -> Result<SavedWorkflowSnapshot, Error> {
    select_workflow_kind(bytes, selected_id, cached, WorkflowVisibility::User)
}

fn select_workflow_kind(
    bytes: &[u8],
    selected_id: &str,
    cached: &WorkflowDefinitionRecord,
    kind: WorkflowVisibility,
) -> Result<SavedWorkflowSnapshot, Error> {
    use sha2::{Digest, Sha256};
    if selected_id.is_empty() || cached.id != selected_id {
        return Err(Error::Changed);
    }
    let records: Vec<WorkflowDefinitionRecord> =
        serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
    let mut seen = HashSet::new();
    if records
        .iter()
        .any(|record| record.id.is_empty() || !seen.insert(record.id.as_str()))
    {
        return Err(Error::DuplicateId);
    }
    let record = records
        .into_iter()
        .find(|record| record.id == selected_id)
        .ok_or(Error::Missing)?;
    if record.visibility != kind || &record != cached {
        return Err(Error::Changed);
    }
    if record.definition_yaml.is_empty()
        || chrono::DateTime::parse_from_rfc3339(&record.created_at).is_err()
        || chrono::DateTime::parse_from_rfc3339(&record.updated_at).is_err()
    {
        return Err(Error::Invalid);
    }
    // Serde preserves the YAML string byte-for-byte; the hash also incorporates
    // exact record ID, visibility, birth, and modification time.
    let encoded = serde_json::to_vec(&("datazen-saved-workflow-source-v1", &record))
        .map_err(|_| Error::Invalid)?;
    Ok(SavedWorkflowSnapshot {
        record,
        content_revision: Sha256::digest(encoded).into(),
    })
}

fn on_disappearance(error: Error) -> Error {
    if error == Error::Missing {
        Error::Changed
    } else {
        error
    }
}

pub(super) fn recheck(
    anchor: &ProfileAnchor,
    data_dir: &Path,
    expected: &Revision,
) -> Result<(), Error> {
    if current(anchor, data_dir).map_err(on_disappearance)? == *expected {
        Ok(())
    } else {
        Err(Error::Changed)
    }
}

/// Equality describes observed bytes only. There is no writer lock and
/// this receipt can be stale immediately after returning.
#[derive(PartialEq, Eq)]
struct PairRevision {
    workflows: Revision,
    dashboards: Revision,
}

pub(super) struct LinkedWidget {
    pub(super) board_id: String,
    pub(super) widget_id: String,
}

pub(super) struct LinkedObservation {
    pub(super) links: Vec<LinkedWidget>,
    selected_id: String,
    revision: PairRevision,
}

fn stable_pair(root: &File) -> Result<PairRevision, Error> {
    let workflows = receipt(root, Leaf::Workflows)?;
    let dashboards = receipt(root, Leaf::Dashboards)?;
    if receipt(root, Leaf::Workflows).map_err(on_disappearance)? != workflows
        || receipt(root, Leaf::Dashboards).map_err(on_disappearance)? != dashboards
    {
        return Err(Error::Changed);
    }
    Ok(PairRevision {
        workflows,
        dashboards,
    })
}

fn project_links(pair: PairRevision, selected_id: &str) -> Result<LinkedObservation, Error> {
    let rows = parse(&pair.workflows.bytes)?;
    if selected_id.trim().is_empty() || !rows.iter().any(|row| row.id == selected_id) {
        return Err(Error::Missing);
    }
    let text = std::str::from_utf8(&pair.dashboards.bytes).map_err(|_| Error::Invalid)?;
    if !known_dashboard_document(text, false) {
        return Err(Error::Invalid);
    }
    let document: DashboardDocument = serde_json::from_str(text).map_err(|_| Error::Invalid)?;
    if !FileDashboardStore::catalog_is_valid(&document) {
        return Err(Error::Invalid);
    }
    let links = document
        .widgets
        .into_iter()
        .filter(|row| row.workflow_id == selected_id)
        .map(|row| LinkedWidget {
            board_id: row.dashboard_id,
            widget_id: row.id,
        })
        .collect();
    Ok(LinkedObservation {
        links,
        selected_id: selected_id.to_owned(),
        revision: pair,
    })
}

pub(super) fn observe_links(
    anchor: &ProfileAnchor,
    data_dir: &Path,
    selected_id: &str,
) -> Result<LinkedObservation, Error> {
    if !anchor.app_root_matches(data_dir) {
        return Err(Error::Unavailable);
    }
    let root = anchor.try_clone_current_root().ok_or(Error::Unavailable)?;
    let result = project_links(stable_pair(&root)?, selected_id)?;
    anchor.try_clone_current_root().ok_or(Error::Changed)?;
    Ok(result)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum RevalidationError {
    Intent(workflow_transaction_lock::Error),
    Observation(Error),
}

/// Exact match under one cooperating lock, not an authorization or an
/// atomic view against legacy writers. Keep the lock alive while using this
/// observation. There is deliberately no conversion to a mutation token.
pub(super) struct RevalidatedLinks<'a> {
    _intent: &'a Intent,
    _current: LinkedObservation,
}

fn require_same_revision(
    expected: &LinkedObservation,
    current: &LinkedObservation,
) -> Result<(), Error> {
    if expected.selected_id != current.selected_id || expected.revision != current.revision {
        return Err(Error::Changed);
    }
    Ok(())
}

pub(super) fn revalidate_links_under_intent<'a>(
    intent: &'a Intent,
    anchor: &ProfileAnchor,
    data_dir: &Path,
    expected: &LinkedObservation,
) -> Result<RevalidatedLinks<'a>, RevalidationError> {
    intent
        .verify_current_for_commit(anchor, data_dir)
        .map_err(RevalidationError::Intent)?;
    let current = observe_links(anchor, data_dir, &expected.selected_id)
        .map_err(|error| RevalidationError::Observation(on_disappearance(error)))?;
    require_same_revision(expected, &current).map_err(RevalidationError::Observation)?;
    intent
        .verify_current_for_commit(anchor, data_dir)
        .map_err(RevalidationError::Intent)?;
    Ok(RevalidatedLinks {
        _intent: intent,
        _current: current,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};
    #[test]
    fn missing_symlink_replacement_and_caps_are_not_accepted() {
        let tmp = tempfile::tempdir().unwrap();
        let root = File::open(tmp.path()).unwrap();
        let path = tmp.path().join(Leaf::Workflows.name());
        assert!(matches!(
            receipt(&root, Leaf::Workflows),
            Err(Error::Missing)
        ));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
        fs::write(&path, b"[]").unwrap();
        let before = receipt(&root, Leaf::Workflows).unwrap();
        assert!(receipt(&root, Leaf::Workflows).unwrap() == before);
        let new = tmp.path().join("next");
        fs::write(&new, b"[]").unwrap();
        fs::rename(&new, &path).unwrap();
        assert!(receipt(&root, Leaf::Workflows).unwrap() != before);
        fs::rename(&path, &new).unwrap();
        symlink(&new, &path).unwrap();
        assert!(matches!(
            receipt(&root, Leaf::Workflows),
            Err(Error::Unavailable)
        ));
        fs::remove_file(&path).unwrap();
        fs::hard_link(&new, &path).unwrap();
        assert!(matches!(
            receipt(&root, Leaf::Workflows),
            Err(Error::Unavailable)
        ));
        fs::remove_file(&new).unwrap();
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_len(LIMIT + 1)
            .unwrap();
        assert!(matches!(
            receipt(&root, Leaf::Workflows),
            Err(Error::Oversize)
        ));
    }
    #[test]
    fn claims_in_legacy_rows_do_not_grant_origin() {
        let input = br#"[{"id":"native","name":"My workflow","description":"","visibility":"user","definitionYaml":"author: me","createdAt":"","updatedAt":"","nativeProvenance":{"origin":"nativeUserCreate"}}]"#;
        let rows = parse(input).unwrap();
        assert_eq!(rows[0].id, "native");
        assert_eq!(rows[0].title, "My workflow");
        let document = std::str::from_utf8(input).unwrap();
        let hidden = document.replace("\"user\"", "\"dashboardHidden\"");
        assert!(parse(hidden.as_bytes()).unwrap().is_empty());
        let row = &document[1..document.len() - 1];
        assert!(matches!(
            parse(format!("[{row},{row}]").as_bytes()),
            Err(Error::DuplicateId)
        ));
        assert_eq!(on_disappearance(Error::Missing), Error::Changed);
        assert!(matches!(parse(b"{}"), Err(Error::Invalid)));
    }
    #[test]
    fn stable_pair_projects_exact_ids_without_changing_synthetic_documents() {
        use super::super::{dashboard_rules, empty_dashboard, visible_workflow_widget, ViewMode};
        let tmp = tempfile::tempdir().unwrap();
        let root = File::open(tmp.path()).unwrap();
        let workflows = tmp.path().join(Leaf::Workflows.name());
        let dashboards = tmp.path().join(Leaf::Dashboards.name());
        let records = br#"[{"id":"chosen","name":"Same","description":"","visibility":"user","definitionYaml":"","createdAt":"","updatedAt":""},{"id":"other","name":"Same","description":"","visibility":"user","definitionYaml":"","createdAt":"","updatedAt":""}]"#;
        fs::write(&workflows, records).unwrap();
        assert!(matches!(stable_pair(&root), Err(Error::Missing)));
        assert!(!dashboards.exists());
        let board = empty_dashboard("board", "Same");
        let mut document = DashboardDocument {
            dashboards: vec![dashboard_rules::dashboard_to_record(&board)],
            ..DashboardDocument::default()
        };
        for id in ["chosen", "other"] {
            let mut widget =
                visible_workflow_widget(&board, id, "Same".into(), ViewMode::Table, None);
            widget.id = format!("widget-{id}");
            document
                .widgets
                .push(dashboard_rules::widget_to_record(&widget, &board.id, 0));
        }
        let bytes = serde_json::to_vec(&document).unwrap();
        fs::write(&dashboards, &bytes).unwrap();
        let result = project_links(stable_pair(&root).unwrap(), "chosen").unwrap();
        assert_eq!(result.links.len(), 1);
        assert_eq!(result.links[0].board_id, "board");
        assert_eq!(result.links[0].widget_id, "widget-chosen");
        assert_eq!(fs::read(&dashboards).unwrap(), bytes);
        assert_eq!(fs::read(&workflows).unwrap().as_slice(), records);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);

        let same = project_links(stable_pair(&root).unwrap(), "chosen").unwrap();
        assert_eq!(require_same_revision(&result, &same), Ok(()));
        let other = project_links(stable_pair(&root).unwrap(), "other").unwrap();
        assert_eq!(require_same_revision(&result, &other), Err(Error::Changed));

        // Same selected references and different exact durable bytes still conflict.
        let mut changed_bytes = bytes;
        changed_bytes.push(b' ');
        fs::write(&dashboards, changed_bytes).unwrap();
        let changed = project_links(stable_pair(&root).unwrap(), "chosen").unwrap();
        assert_eq!(
            require_same_revision(&result, &changed),
            Err(Error::Changed)
        );

        document.widgets[0].dashboard_id = "dangling".into();
        fs::write(dashboards, serde_json::to_vec(&document).unwrap()).unwrap();
        assert!(matches!(
            project_links(stable_pair(&root).unwrap(), "chosen"),
            Err(Error::Invalid)
        ));
    }

    #[test]
    fn saved_source_disk_must_match_exact_cached_record_and_id() {
        let dir = tempfile::tempdir().unwrap();
        let root = File::open(dir.path()).unwrap();
        let path = dir.path().join(Leaf::Workflows.name());
        let timestamp = "2026-01-01T00:00:00Z".to_owned();
        let saved = WorkflowDefinitionRecord {
            id: "chosen".into(),
            name: "Same".into(),
            description: String::new(),
            visibility: WorkflowVisibility::User,
            definition_yaml: "id: chosen\n".into(),
            created_at: timestamp.clone(),
            updated_at: timestamp,
        };
        let mut other = saved.clone();
        other.id = "other".into();
        let bytes = serde_json::to_vec(&[saved.clone(), other.clone()]).unwrap();
        fs::write(&path, &bytes).unwrap();
        let read = || receipt(&root, Leaf::Workflows).unwrap().bytes;
        let a = select_saved_workflow(&read(), "chosen", &saved).unwrap();
        assert_eq!(a.record, saved);
        assert_ne!(
            a.content_revision,
            select_saved_workflow(&read(), "other", &other)
                .unwrap()
                .content_revision
        );
        assert!(matches!(
            select_saved_workflow(&read(), "other", &saved),
            Err(Error::Changed)
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);

        let mut changed = saved.clone();
        changed.definition_yaml.push(' ');
        fs::write(
            &path,
            serde_json::to_vec(&[changed.clone(), other]).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            select_saved_workflow(&read(), "chosen", &saved),
            Err(Error::Changed)
        ));
        assert_ne!(
            a.content_revision,
            select_saved_workflow(&read(), "chosen", &changed)
                .unwrap()
                .content_revision
        );

        fs::write(
            &path,
            serde_json::to_vec(&[changed.clone(), changed.clone()]).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            select_saved_workflow(&read(), "chosen", &changed),
            Err(Error::DuplicateId)
        ));
    }

    #[test]
    fn real_profile_anchor_and_intent_revalidate_then_refuse_changed_bytes() {
        use crate::startup_diagnostics_consent::DefaultProfile;
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let scratch = tempfile::tempdir().unwrap();
        let base = scratch.path().canonicalize().unwrap();
        let root = base.join("datazen-native");
        fs::create_dir(&root).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let connections = root.join("connections.json");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&connections)
            .unwrap()
            .write_all(br#"{"connections":[]}"#)
            .unwrap();
        fs::set_permissions(&connections, fs::Permissions::from_mode(0o600)).unwrap();
        let anchor = ProfileAnchor::capture(DefaultProfile {
            connections: &connections,
            override_present: false,
            xdg_data_home: Some(base.as_os_str()),
            home: None,
        })
        .unwrap();
        let workflows = root.join(Leaf::Workflows.name());
        let dashboards = root.join(Leaf::Dashboards.name());
        let workflow_bytes = br#"[{"id":"chosen","name":"Chosen","description":"","visibility":"user","definitionYaml":"","createdAt":"","updatedAt":""}]"#;
        let dashboard_bytes = serde_json::to_vec(&DashboardDocument::default()).unwrap();
        fs::write(&workflows, workflow_bytes).unwrap();
        fs::write(&dashboards, &dashboard_bytes).unwrap();
        let expected = observe_links(&anchor, &root, "chosen").unwrap();
        let intent = Intent::acquire(&anchor, &root).unwrap();
        {
            let verified =
                revalidate_links_under_intent(&intent, &anchor, &root, &expected).unwrap();
            assert!(verified._current.links.is_empty());
        }
        assert_eq!(fs::read(&workflows).unwrap().as_slice(), workflow_bytes);
        assert_eq!(fs::read(&dashboards).unwrap(), dashboard_bytes);

        // Deliberately emulate a nonparticipating legacy writer in this private fixture.
        let mut changed = dashboard_bytes;
        changed.push(b' ');
        fs::write(&dashboards, &changed).unwrap();
        assert!(matches!(
            revalidate_links_under_intent(&intent, &anchor, &root, &expected),
            Err(RevalidationError::Observation(Error::Changed))
        ));
        assert_eq!(fs::read(workflows).unwrap().as_slice(), workflow_bytes);
        assert_eq!(fs::read(dashboards).unwrap(), changed);
    }
}

// Read-only, exact pair admission for the isolated legacy report candidate.
#[cfg(any(test, feature = "native-legacy-dashboard-report"))]
#[derive(PartialEq)]
pub(super) struct LegacyReportObservation {
    pair: PairRevision,
    pub(super) plan: datazen_driver_api::retained_report::ReportSelect,
}

#[cfg(any(test, feature = "native-legacy-dashboard-report"))]
pub(super) fn observe_legacy_report(
    anchor: &ProfileAnchor,
    data: &Path,
    request: &datazen_ui_api::native_legacy_dashboard_report::RunRequest,
    connection: &str,
    namespace: &str,
) -> Result<LegacyReportObservation, Error> {
    use datazen::workflow::domain::model::{WorkflowDefinition, WorkflowStep};
    if !anchor.app_root_matches(data) || connection.is_empty() {
        return Err(Error::Unavailable);
    }
    let root = anchor.try_clone_current_root().ok_or(Error::Unavailable)?;
    let pair = stable_pair(&root)?;
    let text = std::str::from_utf8(&pair.dashboards.bytes).map_err(|_| Error::Invalid)?;
    if !known_dashboard_document(text, false) {
        return Err(Error::Invalid);
    }
    let doc: DashboardDocument = serde_json::from_str(text).map_err(|_| Error::Invalid)?;
    if !FileDashboardStore::catalog_is_valid(&doc) {
        return Err(Error::Invalid);
    }
    if !super::legacy_report_candidate::allowed_widget(&doc, request) {
        return Err(Error::Changed);
    }
    let records: Vec<WorkflowDefinitionRecord> =
        serde_json::from_slice(&pair.workflows.bytes).map_err(|_| Error::Invalid)?;
    let mut seen = HashSet::new();
    if records
        .iter()
        .any(|r| r.id.is_empty() || !seen.insert(r.id.as_str()))
    {
        return Err(Error::DuplicateId);
    }
    let record = records
        .iter()
        .find(|r| r.id == request.workflow_id)
        .ok_or(Error::Missing)?;
    if record.visibility != WorkflowVisibility::DashboardHidden {
        return Err(Error::Changed);
    }
    let definition: WorkflowDefinition =
        serde_yaml::from_str(&record.definition_yaml).map_err(|_| Error::Invalid)?;
    if definition.id != request.workflow_id
        || definition.visibility != WorkflowVisibility::DashboardHidden
        || !matches!(definition.version.as_deref(), None | Some("1"))
        || definition.connection.as_deref() != Some(connection)
        || definition
            .database
            .as_deref()
            .is_some_and(|saved| saved != namespace)
        || !definition.blocks.is_empty()
        || !definition.variables.is_empty()
        || definition.output.is_some()
        || definition.schedule.is_some()
        || definition.error_handling.is_some()
        || !matches!(definition.timeout_secs, None | Some(60))
    {
        return Err(Error::Changed);
    }
    let [WorkflowStep::Query {
        id,
        sql,
        connection: None,
        database: None,
        timeout_secs: None | Some(60),
        on_error: None,
    }] = definition.steps.as_slice()
    else {
        return Err(Error::Invalid);
    };
    if id != "q1" {
        return Err(Error::Invalid);
    }
    let plan = super::legacy_report_candidate::parse(sql, namespace).ok_or(Error::Invalid)?;
    if stable_pair(&root)? != pair {
        return Err(Error::Changed);
    }
    anchor.try_clone_current_root().ok_or(Error::Changed)?;
    Ok(LegacyReportObservation { pair, plan })
}

// Exact persisted board and hidden recipe for the opt-in integer Table lane.
#[cfg(any(test, feature = "native-legacy-dashboard-report"))]
#[derive(PartialEq, Eq)]
pub(crate) struct IntegerTableObservation {
    pub(crate) chart_json: Option<String>,
    pair: PairRevision,
    pub(crate) widget_birth: [u8; 32],
    pub(crate) workflow_revision: [u8; 32],
}

#[cfg(any(test, feature = "native-legacy-dashboard-report"))]
pub(crate) fn observe_integer_table(
    anchor: &ProfileAnchor,
    data: &Path,
    request: &datazen_ui_api::native_legacy_dashboard_report::RunRequest,
    connection: &str,
    namespace: &str,
) -> Result<
    (
        IntegerTableObservation,
        datazen_driver_api::retained_report::IntegerReportProjection,
    ),
    Error,
> {
    use datazen::workflow::domain::{model::WorkflowStep, repository::decode_definition};
    if request.generation == 0
        || request.board_id != super::DEFAULT_DASHBOARD_ID
        || !anchor.app_root_matches(data)
        || connection.is_empty()
        || namespace.is_empty()
    {
        return Err(Error::Unavailable);
    }
    let root = anchor.try_clone_current_root().ok_or(Error::Unavailable)?;
    let pair = stable_pair(&root)?;
    let raw = std::str::from_utf8(&pair.dashboards.bytes).map_err(|_| Error::Invalid)?;
    if !known_dashboard_document(raw, false) {
        return Err(Error::Invalid);
    }
    let doc: DashboardDocument = serde_json::from_str(raw).map_err(|_| Error::Invalid)?;
    if !FileDashboardStore::catalog_is_valid(&doc) {
        return Err(Error::Invalid);
    }
    let board = doc
        .dashboards
        .iter()
        .find(|b| b.id == request.board_id && b.enabled)
        .ok_or(Error::Changed)?;
    let widget = doc
        .widgets
        .iter()
        .find(|w| {
            w.id == request.widget_id
                && w.dashboard_id == request.board_id
                && w.workflow_id == request.workflow_id
                && w.enabled
        })
        .ok_or(Error::Missing)?;
    if doc
        .widgets
        .iter()
        .filter(|r| r.workflow_id == widget.workflow_id)
        .count()
        != 1
        || doc.query_captures.iter().any(|r| r.widget_id == widget.id)
        || doc
            .workflow_captures
            .iter()
            .any(|r| r.widget_id == widget.id)
        || doc
            .pending_query_reports
            .iter()
            .any(|r| r.widget_id == widget.id)
    {
        return Err(Error::Changed);
    }
    let records: Vec<WorkflowDefinitionRecord> =
        serde_json::from_slice(&pair.workflows.bytes).map_err(|_| Error::Invalid)?;
    let mut seen = HashSet::new();
    if records
        .iter()
        .any(|w| w.id.is_empty() || !seen.insert(w.id.as_str()))
    {
        return Err(Error::DuplicateId);
    }
    let record = records
        .iter()
        .find(|w| w.id == request.workflow_id)
        .ok_or(Error::Missing)?;
    if !super::stock_sql_add::is_generated_sql_recipe(widget, record) {
        return Err(Error::Changed);
    }
    let def = decode_definition(&record.definition_yaml).map_err(|_| Error::Invalid)?;
    if def.connection.as_deref() != Some(connection) || def.database.as_deref() != Some(namespace) {
        return Err(Error::Changed);
    }
    let [WorkflowStep::Query { sql, .. }] = def.steps.as_slice() else {
        return Err(Error::Invalid);
    };
    let plan = parse_integer_table(sql).ok_or(Error::Invalid)?;
    let chart_json = match widget.view_mode.as_str() {
        "table" => None,
        #[cfg(all(
            feature = "native-workflow-widget-run",
            feature = "native-legacy-dashboard-report"
        ))]
        "chart" if saved_scalar_chart(widget, &plan).is_some() => widget.chart_config_json.clone(),
        _ => return Err(Error::Invalid),
    };
    if stable_pair(&root)? != pair {
        return Err(Error::Changed);
    }
    anchor.try_clone_current_root().ok_or(Error::Changed)?;
    use sha2::{Digest, Sha256};
    let widget_id = uuid::Uuid::parse_str(&widget.id).map_err(|_| Error::Invalid)?;
    if widget_id.get_version_num() != 4
        || widget_id.to_string() != widget.id
        || widget.refresh_mode != "manual"
        || widget.refresh_sec.is_some()
    {
        return Err(Error::Changed);
    }
    chrono::DateTime::parse_from_rfc3339(&board.created_at).map_err(|_| Error::Invalid)?;
    chrono::DateTime::parse_from_rfc3339(&widget.created_at).map_err(|_| Error::Invalid)?;
    let birth = serde_json::to_vec(&(
        "datazen-workflow-widget-v1",
        &board.id,
        &board.created_at,
        &widget.id,
        &widget.created_at,
        &widget.workflow_id,
    ))
    .map_err(|_| Error::Invalid)?;
    let workflow_revision = select_workflow_kind(
        &pair.workflows.bytes,
        &request.workflow_id,
        record,
        WorkflowVisibility::DashboardHidden,
    )?
    .content_revision;
    let widget_birth = match chart_json.as_deref() {
        None => Sha256::digest(birth),
        Some(config) => Sha256::digest(
            serde_json::to_vec(&("datazen-scalar-chart-v1", birth, config))
                .map_err(|_| Error::Invalid)?,
        ),
    };
    Ok((
        IntegerTableObservation {
            pair,
            widget_birth: widget_birth.into(),
            workflow_revision,
            chart_json,
        },
        plan,
    ))
}

/// Reject unknown/duplicate keys, omitted axes, or bindings to absent columns.
#[cfg(all(
    feature = "native-workflow-widget-run",
    feature = "native-legacy-dashboard-report"
))]
fn saved_scalar_chart(
    widget: &super::WidgetRecord,
    plan: &datazen_driver_api::retained_report::IntegerReportProjection,
) -> Option<datazen_ui_api::ChartConfig> {
    if widget.view_mode != "chart"
        || widget.alert_json.is_some()
        || !widget.enabled
        || widget.refresh_mode != "manual"
        || widget.refresh_sec.is_some()
    {
        return None;
    }
    parse_saved_chart(widget.chart_config_json.as_deref()?, plan)
}

#[cfg(all(
    feature = "native-workflow-widget-run",
    feature = "native-legacy-dashboard-report"
))]
fn parse_saved_chart(
    raw: &str,
    plan: &datazen_driver_api::retained_report::IntegerReportProjection,
) -> Option<datazen_ui_api::ChartConfig> {
    if raw.len() > 8192 {
        return None;
    }
    super::native_chart_config::raw_fields(raw).ok()?;
    let c: datazen_ui_api::ChartConfig = serde_json::from_str(raw).ok()?;
    if c.time_domain.is_some()
        || c.time_ticks.is_some()
        || serde_json::to_value(&c).ok()? != serde_json::from_str::<serde_json::Value>(raw).ok()?
    {
        return None;
    }
    let projected =
        |name: &str| name == plan.primary_key || plan.additional.iter().any(|s| s == name);
    let x = c.x_axis.as_deref()?;
    if !projected(x)
        || c.y_axes.is_empty()
        || c.y_axes.len() > 8
        || c.y_axes.iter().any(|s| !projected(s))
        || c.y_axes.iter().collect::<HashSet<_>>().len() != c.y_axes.len()
        || c.group_by.as_deref().is_some_and(|s| !projected(s))
    {
        return None;
    }
    Some(c)
}

#[cfg(all(
    feature = "native-workflow-widget-run",
    feature = "native-legacy-dashboard-report"
))]
pub(super) fn scalar_chart_source(
    widget: &super::WidgetRecord,
    record: &WorkflowDefinitionRecord,
) -> Option<datazen_ui_api::NativeDashboardWidgetSource> {
    use datazen::workflow::domain::{model::WorkflowStep, repository::decode_definition};
    if widget.view_mode != "chart" || !super::stock_sql_add::is_generated_sql_recipe(widget, record) {
        return None;
    }
    let def = decode_definition(&record.definition_yaml).ok()?;
    let [WorkflowStep::Query { sql, .. }] = def.steps.as_slice() else {
        return None;
    };
    let plan = parse_integer_table(sql)?;
    use datazen_ui_api::NativeDashboardWidgetSource as Source;
    Some(if saved_scalar_chart(widget, &plan).is_some() {
        Source::IdleSqlChart
    } else {
        Source::UnsupportedWidget
    })
}

/// Deliberately narrow: exact ordered projection, with no raw execution path.
#[cfg(any(test, feature = "native-legacy-dashboard-report"))]
pub(super) fn parse_integer_table(
    sql: &str,
) -> Option<datazen_driver_api::retained_report::IntegerReportProjection> {
    use datazen_driver_api::retained_report::IntegerReportProjection;
    fn ident(s: &str) -> bool {
        s.len() <= 128
            && s.as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }
    if sql.len() > 2048 {
        return None;
    }
    let sql = sql.trim();
    let sql = sql.strip_suffix(';').unwrap_or(sql);
    let tokens: Vec<_> = sql.split_ascii_whitespace().collect();
    let [select, columns @ .., from, table, order, by, key, asc, limit, count] = tokens.as_slice()
    else {
        return None;
    };
    if [
        (*select, "SELECT"),
        (*from, "FROM"),
        (*order, "ORDER"),
        (*by, "BY"),
        (*asc, "ASC"),
        (*limit, "LIMIT"),
    ]
    .into_iter()
    .any(|(a, b)| !a.eq_ignore_ascii_case(b))
        || !ident(table)
        || !ident(key)
        || !count.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let count: u16 = count.parse().ok()?;
    if !(1..=256).contains(&count) {
        return None;
    }
    let joined = columns.join(" ");
    let mut cols: Vec<_> = joined.split(',').map(str::trim).collect();
    if !(2..=8).contains(&cols.len()) || cols[0] != *key || !cols.iter().all(|s| ident(s)) {
        return None;
    }
    let mut seen = HashSet::new();
    if cols.iter().any(|s| !seen.insert(s.to_ascii_lowercase())) {
        return None;
    }
    cols.remove(0);
    Some(IntegerReportProjection {
        table: (*table).to_owned(),
        primary_key: (*key).to_owned(),
        additional: cols.into_iter().map(str::to_owned).collect(),
        limit: count,
    })
}

#[cfg(test)]
#[test]
fn integer_table_plan_rejects_semantic_broadening() {
    let p =
        parse_integer_table("SELECT id, qty, tax FROM reports ORDER BY id ASC LIMIT 128;").unwrap();
    assert_eq!(
        (p.table.as_str(), p.primary_key.as_str(), p.limit),
        ("reports", "id", 128)
    );
    assert_eq!(p.additional, vec!["qty".to_string(), "tax".to_string()]);
    for sql in [
        "SELECT id, qty FROM reports ORDER BY id DESC LIMIT 128",
        "SELECT id, qty FROM reports ORDER BY id ASC LIMIT 257",
        "SELECT id, qty FROM reports ORDER BY id ASC LIMIT 1; SELECT 1",
        "SELECT id, QTY, qty FROM reports ORDER BY id ASC LIMIT 1",
        "SELECT id, qty FROM main.reports ORDER BY id ASC LIMIT 128",
        "SELECT id, qty FROM reports WHERE id=1 ORDER BY id ASC LIMIT 128",
        "SELECT id, qty FROM reports ORDER BY qty ASC LIMIT 128",
    ] {
        assert!(parse_integer_table(sql).is_none(), "{sql}");
    }
}

#[cfg(all(
    test,
    feature = "native-workflow-widget-run",
    feature = "native-legacy-dashboard-report"
))]
#[test]
fn saved_chart_requires_exact_explicit_projected_configuration() {
    let plan =
        parse_integer_table("SELECT id, city, total FROM reports ORDER BY id ASC LIMIT 6").unwrap();
    let config = datazen_ui_api::ChartConfig {
        chart_type: datazen_ui_api::ChartType::Line,
        x_axis: Some("city".into()),
        y_axes: vec!["total".into()],
        show_values: true,
        ..Default::default()
    };
    let raw = serde_json::to_string(&config).unwrap();
    assert_eq!(parse_saved_chart(&raw, &plan), Some(config));
    for bad in [
        raw.replace("city", "unknown"),
        raw.replace("total", "wrong"),
        raw.replace(r#""city""#, "null"),
        raw.replacen('{', r#"{"extra":true,"#, 1),
        raw.replacen('{', r#"{"xAxis":"id","#, 1),
    ] {
        assert!(parse_saved_chart(&bad, &plan).is_none());
    }
}
