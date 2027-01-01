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
mod tests;
