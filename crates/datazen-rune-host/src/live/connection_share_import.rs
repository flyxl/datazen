//! Apply a connection-share import off the render thread.

use std::sync::{mpsc, Arc};

use datazen::connection_import::{
    detect_import_path, parse_from_app, parse_import_file, ImportApp, PathContext,
};
use datazen_ui_api::native_connection_import::{Delivery, Failure, Request, Source};
use datazen_ui_api::ConnectionImportResult;

#[derive(Default)]
pub(super) struct Worker {
    pending: Option<(u64, mpsc::Receiver<Result<ConnectionImportResult, Failure>>)>,
}

impl Worker {
    pub(super) fn begin(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        repository: Arc<crate::FileConnectionRepository>,
        request: Request,
    ) -> Result<(), Failure> {
        if self.pending.is_some() {
            return Err(Failure::Unavailable);
        }
        let (send, receive) = mpsc::channel();
        let epoch = request.epoch;
        runtime.spawn_blocking(move || {
            let _ = send.send(import(&repository, request));
        });
        self.pending = Some((epoch, receive));
        Ok(())
    }

    pub(super) fn poll(&mut self) -> Option<Delivery> {
        let (epoch, receive) = self.pending.as_ref()?;
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(Failure::Unavailable),
        };
        let epoch = *epoch;
        self.pending = None;
        Some(Delivery { epoch, result })
    }
}

pub(super) fn detect(client: &str) -> Option<(String, bool)> {
    let detected = detect_import_path(ImportApp::parse(client).ok()?, &PathContext::from_env());
    Some((detected.path, detected.found))
}

fn import(
    repository: &crate::FileConnectionRepository,
    request: Request,
) -> Result<ConnectionImportResult, Failure> {
    let password = request.password.trim();
    let password = (!password.is_empty()).then_some(password);
    let parsed = match request.source {
        Source::File(path) => {
            let bytes = std::fs::read(&path).map_err(|_| Failure::Read)?;
            parse_import_file(&path, &bytes, password)
        }
        Source::App { client, path } => {
            let client = ImportApp::parse(client).map_err(|_| Failure::Format)?;
            parse_from_app(client, Some(&path), password, &PathContext::from_env())
        }
    }
    .map_err(|error| {
        let message = error.to_string();
        if message.contains("wrong password") || message.contains("wrong passphrase") {
            Failure::WrongPassword
        } else if message.contains("Password is required") {
            Failure::PasswordRequired
        } else if message.contains("No connection files to import") {
            Failure::Empty
        } else if message.starts_with("Failed to read ") {
            Failure::Read
        } else {
            Failure::Format
        }
    })?;
    repository
        .import_shared_connections(&crate::host_connection_scope(), parsed)
        .map_err(|_| Failure::Write)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_share_import_is_atomic_and_overwrites_only_matching_ids() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("connections.json");
        std::fs::write(&store, br#"{"connections":[{"id":"same","name":"Old","databaseType":"sqlite"},{"id":"keep","name":"Example","databaseType":"sqlite"}],"groups":["Existing"],"future":true}"#).unwrap();
        let repository = crate::FileConnectionRepository::open(&store).unwrap();
        let fixture = dir.path().join("fixture.datazenconnection");
        let mut selected = crate::store::test_support::sqlite_config("same", None);
        selected.name = "Example".into();
        selected.group = Some("Sample".into());
        let bytes =
            datazen::connection_import::build_tableplus_export(&[selected], "share-passphrase")
                .unwrap();
        std::fs::write(&fixture, bytes).unwrap();
        let request = |password: &str| Request {
            epoch: 1,
            source: Source::File(fixture.clone()),
            password: password.into(),
        };
        let before = std::fs::read(&store).unwrap();
        assert_eq!(
            import(&repository, request("incorrect")),
            Err(Failure::WrongPassword)
        );
        assert_eq!(std::fs::read(&store).unwrap(), before);
        let result = import(&repository, request("share-passphrase")).unwrap();
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
        let rows = after["connections"].as_array().unwrap();
        assert_eq!(
            rows.iter().filter(|row| row["name"] == "Example").count(),
            2
        );
        assert!(rows.iter().any(|row| row["id"] == "keep"));
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (result.imported, result.overwritten, result.groups_added),
            (0, 1, 0)
        );
        assert!(after["groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|group| group == "Existing"));
        assert!(after["groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|group| group == "Sample"));
        assert_eq!(after["future"], true);
    }
}
