use super::{
    check_scope, ConnectionRepositoryError, ConnectionScope, FileConnectionRepository, StoreFile,
};
use datazen_driver_api::DatabaseType;

impl FileConnectionRepository {
    pub fn saved_driver_kind(
        &self,
        scope: &ConnectionScope,
        saved_id: &str,
    ) -> Result<Option<DatabaseType>, ConnectionRepositoryError> {
        check_scope(scope)?;
        if saved_id.is_empty() {
            return Ok(None);
        }

        let stored = StoreFile::read(&self.path)?;
        let mut matching = stored
            .connections
            .iter()
            .map(|row| row.config())
            .filter(|config| config.id == saved_id);
        let Some(config) = matching.next() else {
            return Ok(None);
        };
        if matching.next().is_some() {
            return Err(ConnectionRepositoryError::BackendUnavailable(
                "the saved connection ID is ambiguous".into(),
            ));
        }
        Ok(Some(config.database_type.clone()))
    }
}

#[cfg(test)]
mod tests;
