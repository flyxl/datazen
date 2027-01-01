//! Native saved tunnel deletion after review of the exact reference set.
use super::*;
use crate::{store::try_catalog_write_lock, FileConnectionRepository};
use datazen_ui_api::{NativeTunnelDeleteError as DeleteError, NativeTunnelDeleteReview};

fn selected(rows: &[Value], id: &str) -> Result<usize, DeleteError> {
    rows.iter()
        .position(|row| row.get("id").and_then(Value::as_str) == Some(id))
        .ok_or(DeleteError::Changed)
}

impl NativeTunnelFile {
    pub(crate) fn review_delete(
        &self,
        ticket: &str,
        profiles: &FileConnectionRepository,
    ) -> Result<NativeTunnelDeleteReview, DeleteError> {
        let (id, revision) = self
            .inspections
            .lock()
            .map_err(|_| DeleteError::Unavailable)?
            .get(ticket)
            .cloned()
            .ok_or(DeleteError::Changed)?;
        let rows = self
            .strict_document()
            .map_err(|_| DeleteError::Unavailable)?;
        let row = &rows[selected(&rows, &id)?];
        let tunnel = summary(row).map_err(|_| DeleteError::Unavailable)?;
        if inspection_digest(row).map_err(|_| DeleteError::Unavailable)? != revision {
            return Err(DeleteError::Changed);
        }
        let references = profiles.review_tunnel_references(&id)?;
        Ok(NativeTunnelDeleteReview {
            tunnel,
            connection_names: references.names,
            tunnel_revision: revision,
            references_revision: references.revision,
        })
    }

    pub(crate) fn delete_reviewed(
        &self,
        review: &NativeTunnelDeleteReview,
        profiles: &FileConnectionRepository,
    ) -> Result<(), DeleteError> {
        let parent = self.path.parent().ok_or(DeleteError::Unavailable)?;
        let _lock = try_catalog_write_lock(&self.path).map_err(|_| DeleteError::Unavailable)?;
        let rows = self
            .strict_document()
            .map_err(|_| DeleteError::Unavailable)?;
        let index = selected(&rows, &review.tunnel.id)?;
        let selected = &rows[index];
        let current = summary(selected).map_err(|_| DeleteError::Unavailable)?;
        if inspection_digest(selected).map_err(|_| DeleteError::Unavailable)?
            != review.tunnel_revision
        {
            return Err(DeleteError::Changed);
        }

        // Stage the tunnel replacement before unbinding. Once unbound, a
        // failure to publish leaves an unreferenced tunnel and can be retried.
        let mut remaining = rows.clone();
        remaining.remove(index);
        let mut stage =
            tempfile::NamedTempFile::new_in(parent).map_err(|_| DeleteError::Unavailable)?;
        serde_json::to_writer_pretty(stage.as_file_mut(), &remaining)
            .map_err(|_| DeleteError::Unavailable)?;
        stage
            .as_file()
            .sync_all()
            .map_err(|_| DeleteError::Unavailable)?;
        if self
            .strict_document()
            .map_err(|_| DeleteError::Unavailable)?
            != rows
        {
            return Err(DeleteError::Changed);
        }
        profiles.unbind_tunnel_then(&current.id, &review.references_revision, || {
            if self
                .strict_document()
                .map_err(|_| DeleteError::DeleteFailed)?
                != rows
            {
                return Err(DeleteError::DeleteFailed);
            }
            stage
                .persist(&self.path)
                .map_err(|_| DeleteError::DeleteFailed)?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "live_tunnels_delete/tests.rs"]
mod tests;
