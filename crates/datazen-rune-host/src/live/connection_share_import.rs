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
mod tests;
