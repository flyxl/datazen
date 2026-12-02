//! Review and remove one dashboard entity through the local Dashboard store.

use datazen_ui_api::native_dashboard_delete::{Error, Review, Target};
use sha2::{Digest, Sha256};

use super::{
    DashboardDocument, FileDashboardStore, NativeWorkflowDashboardBindError, OrganizationScope,
    host_scope,
};

impl FileDashboardStore {
    pub(crate) fn prepare_delete(
        &self,
        scope: &OrganizationScope,
        target: &Target,
    ) -> Result<Review, Error> {
        let current = self.state.lock().map_err(|_| Error::Unavailable)?;
        self.check_delete_target(scope, &current, target)?;
        Ok(Review {
            target: target.clone(),
            revision: revision(&current)?,
        })
    }

    pub(crate) fn confirm_delete(
        &self,
        scope: &OrganizationScope,
        review: &Review,
    ) -> Result<(), Error> {
        let mut current = self.state.lock().map_err(|_| Error::Unavailable)?;
        self.check_delete_target(scope, &current, &review.target)?;
        if revision(&current)? != review.revision {
            return Err(Error::Changed);
        }

        let mut candidate = current.clone();
        match &review.target.widget {
            Some(widget) => candidate.remove_widget(&widget.id),
            None => candidate.remove_board(&review.target.board.id),
        }
        self.publish_workflow_binding(&current, &candidate)
            .map_err(|error| match error {
                NativeWorkflowDashboardBindError::CatalogChanged => Error::Changed,
                NativeWorkflowDashboardBindError::PersistFailed => Error::SaveFailed,
                _ => Error::Unavailable,
            })?;
        *current = candidate;
        Ok(())
    }

    fn check_delete_target(
        &self,
        scope: &OrganizationScope,
        current: &DashboardDocument,
        target: &Target,
    ) -> Result<(), Error> {
        if *scope != host_scope() {
            return Err(Error::Missing);
        }
        if !self.known_board_shape || !Self::catalog_is_valid(current) {
            return Err(Error::Unavailable);
        }
        let board = current
            .dashboards
            .iter()
            .find(|board| board.id == target.board.id)
            .ok_or(Error::Missing)?;
        if board.name != target.board.name {
            return Err(Error::Changed);
        }
        if let Some(expected) = &target.widget {
            let widget = current
                .widgets
                .iter()
                .find(|widget| widget.id == expected.id && widget.dashboard_id == board.id)
                .ok_or(Error::Missing)?;
            if widget.title != expected.title || widget.workflow_id != expected.workflow_id {
                return Err(Error::Changed);
            }
        }
        Ok(())
    }
}

fn revision(document: &DashboardDocument) -> Result<[u8; 32], Error> {
    let bytes = serde_json::to_vec(document).map_err(|_| Error::Unavailable)?;
    Ok(Sha256::digest(bytes).into())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use datazen::shared::id::OrganizationId;
    use datazen_ui_api::{NativeDashboardBoard, native_dashboard_delete::Widget};

    use super::*;
    use crate::dashboards::{ViewMode, dashboard_rules, empty_dashboard, visible_workflow_widget};

    fn fixture(path: &Path) -> (FileDashboardStore, DashboardDocument, Target) {
        let other = empty_dashboard("default", "Same Name");
        let board = empty_dashboard("ops", "Same Name");
        let make_widget = |board: &_, id: &str| {
            let mut widget = visible_workflow_widget(
                board,
                "workflow",
                "Same Title".into(),
                ViewMode::Table,
                None,
            );
            widget.id = id.to_owned();
            dashboard_rules::widget_to_record(&widget, &board.id, 0)
        };
        let initial = DashboardDocument {
            dashboards: vec![
                dashboard_rules::dashboard_to_record(&other),
                dashboard_rules::dashboard_to_record(&board),
            ],
            widgets: vec![
                make_widget(&other, "other-widget"),
                make_widget(&board, "widget"),
            ],
            ..DashboardDocument::default()
        };
        let target = Target {
            board: NativeDashboardBoard {
                id: board.id,
                name: board.name,
            },
            widget: Some(Widget {
                id: "widget".into(),
                title: "Same Title".into(),
                workflow_id: "workflow".into(),
            }),
        };
        fs::write(path, serde_json::to_vec(&initial).unwrap()).unwrap();
        (FileDashboardStore::open(path).unwrap(), initial, target)
    }

    #[test]
    fn native_dashboard_delete_requires_current_owner_and_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let (store, mut initial, target) = fixture(&path);
        let scope = host_scope();
        let foreign = OrganizationScope::new(OrganizationId::new("other-organization"));
        let foreign_board = Target {
            board: NativeDashboardBoard {
                id: "default".into(),
                name: target.board.name.clone(),
            },
            widget: target.widget.clone(),
        };
        let review = store.prepare_delete(&scope, &target).unwrap();
        assert!(matches!(
            store.prepare_delete(&foreign, &target),
            Err(Error::Missing)
        ));
        assert!(matches!(
            store.prepare_delete(&scope, &foreign_board),
            Err(Error::Missing)
        ));
        assert_eq!(store.confirm_delete(&foreign, &review), Err(Error::Missing));

        // Another window changed the exact visible row without changing its ID.
        initial.widgets[1].title = "New report".into();
        let replaced = serde_json::to_vec(&initial).unwrap();
        fs::write(&path, &replaced).unwrap();
        assert_eq!(store.confirm_delete(&scope, &review), Err(Error::Changed));
        assert_eq!(fs::read(&path).unwrap(), replaced);
        assert!(matches!(
            FileDashboardStore::open(&path)
                .unwrap()
                .prepare_delete(&scope, &target),
            Err(Error::Changed),
        ));
    }

    #[test]
    fn native_dashboard_delete_does_not_reuse_a_review_after_its_catalog_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let (store, initial, target) = fixture(&path);
        let scope = host_scope();
        let board = Target {
            board: target.board.clone(),
            widget: None,
        };
        let board_review = store.prepare_delete(&scope, &board).unwrap();
        let widget_review = store.prepare_delete(&scope, &target).unwrap();
        store.confirm_delete(&scope, &widget_review).unwrap();
        assert_eq!(
            store.confirm_delete(&scope, &widget_review),
            Err(Error::Missing)
        );
        assert_eq!(
            store.confirm_delete(&scope, &board_review),
            Err(Error::Changed)
        );
        let reopened = FileDashboardStore::open(&path).unwrap();
        let current: DashboardDocument = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(current.widgets, initial.widgets[..1]);
        assert_eq!(current.dashboards, initial.dashboards);

        let next = reopened.prepare_delete(&scope, &board).unwrap();
        reopened.confirm_delete(&scope, &next).unwrap();
        let current: DashboardDocument = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(current.widgets, initial.widgets[..1]);
        assert_eq!(current.dashboards, initial.dashboards[..1]);
    }

    #[test]
    fn native_dashboard_delete_permission_failure_preserves_cached_rows_and_can_retry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboards.json");
        let (store, _, target) = fixture(&path);
        let scope = host_scope();
        let review = store.prepare_delete(&scope, &target).unwrap();
        let original = fs::read(&path).unwrap();
        let writable = fs::metadata(&path).unwrap().permissions();
        let mut readonly = writable.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&path, readonly).unwrap();
        assert_eq!(
            store.confirm_delete(&scope, &review),
            Err(Error::SaveFailed)
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(
            store.prepare_delete(&scope, &target).unwrap().revision,
            review.revision
        );

        fs::set_permissions(&path, writable).unwrap();
        store.confirm_delete(&scope, &review).unwrap();
        assert!(matches!(
            store.prepare_delete(&scope, &target),
            Err(Error::Missing)
        ));
    }
}
