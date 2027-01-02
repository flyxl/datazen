//! Scoped history-retention enqueue transport.
use super::*;

#[cfg(unix)]
pub(super) fn enqueue_query_retention(
    jobs: &Mutex<tokio::sync::mpsc::UnboundedSender<HostJob>>,
    owner: datazen_ui_api::native_query_retention::Owner,
    request: datazen_ui_api::native_query_retention::Request,
    reply: crate::history::query_retention_worker::Reply,
) -> Result<(), datazen_ui_api::native_query_retention::Error> {
    use datazen_ui_api::native_query_retention::Error;
    use std::sync::TryLockError;
    jobs.try_lock()
        .map_err(|error| match error {
            TryLockError::WouldBlock => Error::Busy,
            TryLockError::Poisoned(_) => Error::Unavailable,
        })?
        .send(HostJob::QueryRetention(owner, request, reply))
        .map_err(|_| Error::Unavailable)
}

#[cfg(target_os = "linux")]
pub(super) fn enqueue_combined_retention(
    jobs: &Mutex<tokio::sync::mpsc::UnboundedSender<HostJob>>,
    owner: datazen_ui_api::native_combined_retention::Owner,
    request: datazen_ui_api::native_combined_retention::Request,
    reply: crate::history::combined_retention_worker::Reply,
) -> Result<(), datazen_ui_api::native_combined_retention::Error> {
    use datazen_ui_api::native_combined_retention::Error;
    use std::sync::TryLockError;
    jobs.try_lock()
        .map_err(|error| match error {
            TryLockError::WouldBlock => Error::Busy,
            TryLockError::Poisoned(_) => Error::Unavailable,
        })?
        .send(HostJob::CombinedRetention(owner, request, reply))
        .map_err(|_| Error::Unavailable)
}
