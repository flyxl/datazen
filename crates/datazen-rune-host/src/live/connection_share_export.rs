use std::io::Write;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use datazen::connection::application::ConnectionService;
use datazen_ui_api::native_connection_export::{Delivery, Failure, Request};

#[derive(Default)]
pub(super) struct Worker {
    pending: Option<(u64, Receiver<Result<u64, Failure>>)>,
}

impl Worker {
    pub(super) fn begin(
        &mut self,
        runtime: &tokio::runtime::Runtime,
        service: std::sync::Arc<ConnectionService>,
        request: Request,
    ) -> Result<(), Failure> {
        if self.pending.is_some() {
            return Err(Failure::Unavailable);
        }
        let epoch = request.epoch;
        let (send, receive) = mpsc::channel();
        runtime.spawn_blocking(move || {
            let result = futures_executor::block_on(export(&service, request));
            let _ = send.send(result);
        });
        self.pending = Some((epoch, receive));
        Ok(())
    }

    pub(super) fn poll(&mut self) -> Option<Delivery> {
        let (epoch, receive) = self.pending.as_ref()?;
        let epoch = *epoch;
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Failure::Unavailable),
        };
        self.pending = None;
        Some(Delivery { epoch, result })
    }
}

async fn export(service: &ConnectionService, request: Request) -> Result<u64, Failure> {
    let password = request.password.trim();
    if password.is_empty() {
        return Err(Failure::InvalidPassword);
    }
    if !request.destination.is_absolute()
        || !request
            .destination
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("datazenconnection"))
    {
        return Err(Failure::Write);
    }
    let scope = crate::host_connection_scope();
    let connections = service
        .list_plain(&scope)
        .await
        .map_err(|_| Failure::ReadProfiles)?;
    let body = datazen::connection_import::build_tableplus_export(&connections, password)
        .map_err(|_| Failure::Encrypt)?;

    let parent = request.destination.parent().ok_or(Failure::Write)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(|_| Failure::Write)?;
    staged.write_all(&body).map_err(|_| Failure::Write)?;
    staged.as_file().sync_all().map_err(|_| Failure::Write)?;
    staged
        .persist(&request.destination)
        .map_err(|_| Failure::Write)?;
    Ok(connections.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn export_round_trips_via_the_desktop_import_format_and_requires_the_password() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("profiles.json");
        std::fs::write(&source, br#"{"connections":[{"id":"fixture","name":"Local","databaseType":"sqlite","database":"test.sqlite","group":"Sample"}]}"#).unwrap();
        let service = ConnectionService::new(Arc::new(
            crate::FileConnectionRepository::open(&source).unwrap(),
        ));
        let dest = temp.path().join("shared.datazenconnection");
        let export_to = |password: &str| {
            futures_executor::block_on(export(
                &service,
                Request {
                    epoch: 1,
                    destination: dest.clone(),
                    password: password.to_owned(),
                },
            ))
        };
        assert_eq!(export_to(" "), Err(Failure::InvalidPassword));
        assert!(!dest.exists());
        assert_eq!(export_to(" test-share-password "), Ok(1));
        let encrypted = std::fs::read(&dest).unwrap();
        assert!(encrypted.starts_with(&[3, 1]));
        assert!(
            datazen::connection_import::parse_import_file(&dest, &encrypted, Some("wrong"))
                .is_err()
        );
        let imported = datazen::connection_import::parse_import_file(
            &dest,
            &encrypted,
            Some("test-share-password"),
        )
        .unwrap();
        assert_eq!(imported.connections.len(), 1);
        assert_eq!(imported.connections[0].name, "Local");
        assert_eq!(imported.connections[0].group.as_deref(), Some("Sample"));
    }
}
