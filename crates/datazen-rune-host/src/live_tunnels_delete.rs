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
mod tests {
    use super::*;

    #[test]
    fn saved_ssh_delete_checks_the_reviewed_revision_and_unbinds_only_matching_profiles() {
        let root = tempfile::tempdir().unwrap();
        let tunnels = super::super::tests::store(root.path());
        let profile_file = root.path().join("connections.json");
        let records = serde_json::json!([
            {"id":"ssh-fixture","name":"SSH fixture","kind":"ssh","ssh":{"authMethod":"agent"}},
            {"id":"other","name":"Other","kind":"ssh","future":{"preserve":true}},
        ]);
        let mut profiles = serde_json::json!({"connections":[
            {"id":"matching","name":"Matching","databaseType":"sqlite","tunnelId":"ssh-fixture","tunnelKind":"ssh","future":42},
            {"id":"neighbor","name":"Neighbor","databaseType":"sqlite","tunnelId":"other","tunnelKind":"ssh"},
        ],"future":{"extra":true}});
        fs::write(&tunnels.path, serde_json::to_vec(&records).unwrap()).unwrap();
        fs::write(&profile_file, serde_json::to_vec(&profiles).unwrap()).unwrap();
        let repository = FileConnectionRepository::open(&profile_file).unwrap();
        let ticket = tunnels.inspection_rows().unwrap().remove(0).ticket.unwrap();
        let review = tunnels.review_delete(&ticket, &repository).unwrap();
        assert_eq!(review.connection_names, ["Matching"]);

        profiles["connections"][1]["tunnelId"] = "ssh-fixture".into();
        let amended = serde_json::to_vec(&profiles).unwrap();
        fs::write(&profile_file, &amended).unwrap();
        assert_eq!(
            tunnels.delete_reviewed(&review, &repository),
            Err(DeleteError::Changed)
        );
        assert_eq!(fs::read(&profile_file).unwrap(), amended);
        assert_eq!(tunnels.summaries().unwrap().len(), 2);

        profiles["connections"][1]["tunnelId"] = "other".into();
        let original_profiles = serde_json::to_vec(&profiles).unwrap();
        fs::write(&profile_file, &original_profiles).unwrap();
        let mut amended_tunnels = records.clone();
        amended_tunnels[0]["name"] = "Replaced after review".into();
        let amended_tunnels = serde_json::to_vec(&amended_tunnels).unwrap();
        fs::write(&tunnels.path, &amended_tunnels).unwrap();
        assert_eq!(
            tunnels.delete_reviewed(&review, &repository),
            Err(DeleteError::Changed)
        );
        assert_eq!(fs::read(&tunnels.path).unwrap(), amended_tunnels);
        assert_eq!(fs::read(&profile_file).unwrap(), original_profiles);
        fs::write(&tunnels.path, serde_json::to_vec(&records).unwrap()).unwrap();
        tunnels.delete_reviewed(&review, &repository).unwrap();
        profiles["connections"][0]
            .as_object_mut()
            .unwrap()
            .remove("tunnelId");
        profiles["connections"][0]
            .as_object_mut()
            .unwrap()
            .remove("tunnelKind");
        let after: Value = serde_json::from_slice(&fs::read(&profile_file).unwrap()).unwrap();
        assert_eq!(after, profiles);
        let after: Value = serde_json::from_slice(&fs::read(&tunnels.path).unwrap()).unwrap();
        assert_eq!(after, serde_json::json!([records[1]]));
    }

    #[test]
    fn publication_failure_after_unbind_has_a_distinct_result_without_dangling_references() {
        let root = tempfile::tempdir().unwrap();
        let profile_file = root.path().join("connections.json");
        fs::write(&profile_file, br#"{"connections":[{"id":"matching","name":"Matching","databaseType":"sqlite","tunnelId":"ssh-fixture","tunnelKind":"ssh"}]}"#).unwrap();
        let repository = FileConnectionRepository::open(&profile_file).unwrap();
        let review = repository.review_tunnel_references("ssh-fixture").unwrap();
        assert_eq!(
            repository.unbind_tunnel_then("ssh-fixture", &review.revision, || {
                Err(DeleteError::DeleteFailed)
            }),
            Err(DeleteError::DeleteFailed)
        );
        assert!(repository
            .review_tunnel_references("ssh-fixture")
            .unwrap()
            .names
            .is_empty());
    }
}
