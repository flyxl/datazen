//! Edit the selected widget's display title. This is not a workflow rename or SQL edit.
use super::{
    host_scope,
    legacy_report_candidate::allowed_widget,
    native_widget_edit as edit,
    workflow_observation::{observe_legacy_report, LegacyReportObservation},
    FileDashboardStore, OrganizationScope,
};
use crate::startup_diagnostics_consent::ProfileAnchor;
use datazen_ui_api::{
    native_dashboard_widget_edit::{validate_title, Error, Outcome},
    native_legacy_dashboard_report::RunRequest,
};
use std::{
    fs::{File, Metadata},
    path::Path,
};

/// Owned by one mounted editor. Cancel drops the lease without a write.
pub(crate) struct LegacyTitleLease {
    request: RunRequest,
    connection: String,
    namespace: String,
    recipe: LegacyReportObservation,
    original: File,
    raw: Vec<u8>,
    metadata: Metadata,
}

impl FileDashboardStore {
    pub(crate) fn prepare_legacy_title(
        &self,
        scope: &OrganizationScope,
        anchor: &ProfileAnchor,
        data: &Path,
        request: RunRequest,
        connection: &str,
        namespace: &str,
    ) -> Result<(LegacyTitleLease, String), Error> {
        if *scope != host_scope()
            || !self.known_board_shape
            || self.path != data.join("dashboards.json")
            || request.generation == 0
        {
            return Err(Error::Refused);
        }
        let doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&doc) || !allowed_widget(&doc, &request) {
            return Err(Error::Refused);
        }
        let recipe = observe_legacy_report(anchor, data, &request, connection, namespace)
            .map_err(|_| Error::Stale)?;
        let (original, raw, metadata) = self.rename_disk_snapshot(false).map_err(edit::error)?;
        edit::verified(&raw, &doc)?;
        let title = doc
            .widgets
            .iter()
            .find(|w| w.id == request.widget_id)
            .ok_or(Error::Stale)?
            .title
            .clone();
        Ok((
            LegacyTitleLease {
                request,
                connection: connection.into(),
                namespace: namespace.into(),
                recipe,
                original,
                raw,
                metadata,
            },
            title,
        ))
    }

    pub(crate) fn commit_legacy_title(
        &self,
        scope: &OrganizationScope,
        anchor: &ProfileAnchor,
        data: &Path,
        lease: LegacyTitleLease,
        text: &str,
        current: impl FnOnce(&RunRequest) -> bool,
    ) -> Result<Outcome, Error> {
        if *scope != host_scope()
            || !self.known_board_shape
            || self.path != data.join("dashboards.json")
        {
            return Err(Error::Refused);
        }
        validate_title(text)?;
        let title = text.trim();
        let mut doc = self.state.lock().map_err(|_| Error::Unavailable)?;
        if !Self::catalog_is_valid(&doc) || !allowed_widget(&doc, &lease.request) {
            return Err(Error::Stale);
        }
        edit::verified(&lease.raw, &doc)?;
        let i = doc
            .widgets
            .iter()
            .position(|w| w.id == lease.request.widget_id)
            .ok_or(Error::Stale)?;
        let eligible = || {
            current(&lease.request)
                && observe_legacy_report(
                    anchor,
                    data,
                    &lease.request,
                    &lease.connection,
                    &lease.namespace,
                )
                .is_ok_and(|recheck| recheck == lease.recipe)
        };
        if doc.widgets[i].title == title {
            return if eligible() {
                Ok(Outcome::Unchanged)
            } else {
                Err(Error::Stale)
            };
        }
        let updated = chrono::Utc::now().to_rfc3339();
        let patch = edit::patched(&lease.raw, i, &lease.request.widget_id, title, &updated)?;
        self.publish_checked_document(
            &lease.original,
            &lease.raw,
            &lease.metadata,
            &patch,
            eligible,
        )
        .map_err(edit::error)?;
        doc.widgets[i].title = title.to_owned();
        doc.widgets[i].updated_at = updated;
        Ok(Outcome::Updated)
    }
}

#[test]
fn selected_title_preserves_hidden_recipe_and_rejects_stale_edits() {
    use super::DEFAULT_DASHBOARD_ID;
    use crate::startup_diagnostics_consent::DefaultProfile;
    use datazen::dashboard::application::create::hidden_sql_workflow;
    use datazen_ui_api::native_legacy_dashboard_report as ui;
    use std::{fs, os::unix::fs::PermissionsExt};
    let scratch = tempfile::tempdir().unwrap();
    let base = scratch.path().canonicalize().unwrap();
    let data = base.join("datazen-native");
    fs::create_dir(&data).unwrap();
    fs::set_permissions(&data, fs::Permissions::from_mode(0o700)).unwrap();
    let connections = data.join("connections.json");
    fs::write(&connections, br#"{"connections":[]}"#).unwrap();
    fs::set_permissions(&connections, fs::Permissions::from_mode(0o600)).unwrap();
    let anchor = ProfileAnchor::capture(DefaultProfile {
        connections: &connections,
        override_present: false,
        xdg_data_home: Some(base.as_os_str()),
        home: None,
    })
    .unwrap();
    let workflow = format!("dash-wf-{}", uuid::Uuid::new_v4());
    let widget = uuid::Uuid::new_v4().to_string();
    let request = ui::RunRequest {
        board_id: DEFAULT_DASHBOARD_ID.into(),
        widget_id: widget.clone(),
        workflow_id: workflow.clone(),
        generation: 7,
    };
    let recipe = hidden_sql_workflow(
        &workflow,
        "same title",
        "source-A",
        r#"SELECT "name" AS label, "total" AS value FROM main."labels" ORDER BY 1, 2 LIMIT 8"#,
    );
    assert_eq!(recipe.timeout_secs, Some(60));
    let stamp = "2026-01-01T00:00:00Z";
    let workflow_file = data.join("workflows.json");
    let saved=serde_json::to_vec(&serde_json::json!([{
        "id":workflow,"name":"same title","description":"Dashboard hidden query","visibility":"dashboardHidden",
        "definitionYaml":serde_yaml::to_string(&recipe).unwrap(),"createdAt":stamp,"updatedAt":stamp
    }])).unwrap();
    fs::write(&workflow_file, &saved).unwrap();
    fs::write(data.join("dashboards.json"),serde_json::to_vec(&serde_json::json!({
        "dashboards":[{"id":DEFAULT_DASHBOARD_ID,"name":"Fixture","createdAt":stamp,"updatedAt":stamp,
            "layoutCols":12,"layoutRowHeight":100,"enabled":true,"refreshPaused":false}],
        "widgets":[{"id":widget,"dashboardId":DEFAULT_DASHBOARD_ID,"title":"same title","workflowId":workflow,
            "chartConfigJson":serde_json::to_string(&datazen::dashboard::domain::types::ChartConfig::default()).unwrap(),
            "viewMode":"chart","layoutX":0,"layoutY":0,"layoutW":6,"layoutH":3,"refreshMode":"manual",
            "enabled":true,"sortOrder":0,"createdAt":stamp,"updatedAt":stamp}]
    })).unwrap()).unwrap();

    let path = data.join("dashboards.json");
    let original = fs::read(&path).unwrap();
    let mut board: serde_json::Value = serde_json::from_slice(&original).unwrap();
    let mut sibling = board["widgets"][0].clone();
    sibling["id"] = uuid::Uuid::new_v4().to_string().into();
    sibling["workflowId"] = format!("dash-wf-{}", uuid::Uuid::new_v4()).into();
    board["widgets"]
        .as_array_mut()
        .unwrap()
        .push(sibling.clone());
    fs::write(&path, serde_json::to_vec(&board).unwrap()).unwrap();
    let store = FileDashboardStore::open(&path).unwrap();
    let prepare = || {
        store.prepare_legacy_title(
            &host_scope(),
            &anchor,
            &data,
            request.clone(),
            "source-A",
            "main",
        )
    };
    let commit = |lease, title: &str, ok| {
        store.commit_legacy_title(&host_scope(), &anchor, &data, lease, title, |r| {
            ok && r.generation == 7
        })
    };
    let before = fs::read(&path).unwrap();
    let (cancel, name) = prepare().unwrap();
    assert_eq!(name, "same title");
    drop(cancel);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(matches!(
        commit(prepare().unwrap().0, "new", false),
        Err(Error::Stale)
    ));
    let stale = prepare().unwrap().0;
    let mut edited = saved.clone();
    edited.push(b' ');
    fs::write(&workflow_file, &edited).unwrap();
    assert!(matches!(commit(stale, "new", true), Err(Error::Stale)));
    assert_eq!(fs::read(&path).unwrap(), before);
    fs::write(&workflow_file, &saved).unwrap();
    assert!(matches!(
        commit(prepare().unwrap().0, "  new  ", true),
        Ok(Outcome::Updated)
    ));
    let mut updated: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(updated["widgets"][0]["title"], "new");
    assert_eq!(updated["widgets"][1], sibling);
    assert_eq!(fs::read(&workflow_file).unwrap(), saved);
    updated["widgets"][1]["workflowId"] = workflow.into();
    fs::write(&path, serde_json::to_vec(&updated).unwrap()).unwrap();
    let shared = FileDashboardStore::open(&path).unwrap();
    assert!(shared
        .prepare_legacy_title(&host_scope(), &anchor, &data, request, "source-A", "main")
        .is_err());
}
