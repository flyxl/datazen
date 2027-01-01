//! Review and remove one dashboard entity through the local Dashboard store.

use datazen_ui_api::native_dashboard_delete::{Error, Review, Target};
use sha2::{Digest, Sha256};

use super::{
    host_scope, DashboardDocument, FileDashboardStore, NativeWorkflowDashboardBindError,
    OrganizationScope,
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
mod tests;
