//! Saved profile mutation and connected-delete proofs on the live FIFO.
use super::*;

pub(super) fn delete(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_session: &Arc<Mutex<LiveSession>>,
    #[cfg(unix)] worker_schemas: &Arc<
        Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    >,
    #[cfg(unix)] saved_delete: &mut Option<crate::saved_delete_controller::SavedDeleteController>,
    #[cfg(unix)] opened_profile: &Option<(
        datazen_ui_api::native_sql_close::Owner,
        Arc<crate::store::saved_delete::SavedDeleteTicket>,
    )>,
    #[cfg(unix)] opened_other_delete_profile: &Option<(
        datazen_ui_api::native_sql_close::Owner,
        Arc<crate::store::saved_delete::SavedDeleteTicket>,
    )>,
    #[cfg(unix)] recent: &kv_recent::Recent,
    retained: &mut retained_kv::Sessions,
    request: datazen_ui_api::native_saved_delete::Request,
    reply: std::sync::mpsc::Sender<datazen_ui_api::native_saved_delete::Outcome>,
) {
    use datazen_ui_api::native_saved_delete::Outcome;
    #[cfg(unix)]
    let outcome = saved_delete
        .as_mut()
        .map_or(Outcome::Unavailable, |controller| {
            // The main live attachment is owned by this FIFO; no
            // open/close/worker job can overtake this check and commit.
            use datazen_ui_api::native_saved_delete::Request;
            match request {
                Request::PrepareConnected {
                    owner,
                    id,
                    expected_name,
                    live,
                } => {
                    if !worker_session
                        .lock()
                        .is_ok_and(|session| saved_delete_owner(&session).as_ref() == Some(&live))
                    {
                        Outcome::Stale
                    } else if let Some((bound, opened)) = opened_profile
                        .as_ref()
                        .or(opened_other_delete_profile.as_ref())
                    {
                        if bound != &live {
                            Outcome::Stale
                        } else {
                            let updated = recent.delete_ticket();
                            controller.prepare_connected(
                                owner,
                                id,
                                expected_name,
                                live,
                                updated.as_ref().unwrap_or(opened),
                            )
                        }
                    } else {
                        Outcome::Stale
                    }
                }
                Request::ConfirmConnected { owner, id, live } => {
                    let exact = live.clone();
                    let profile_id = id.clone();
                    let outcome =
                        runtime.block_on(controller.confirm_connected(owner, id, live, || {
                            close_saved_delete_owner(worker_session, worker_schemas, &exact)
                        }));
                    if matches!(&outcome, Outcome::ConnectedFinished {
                    close: datazen_ui_api::native_sql_close::Outcome::Closed
                        | datazen_ui_api::native_sql_close::Outcome::DetachedCleanupUnconfirmed,
                    ..
                }) {
                        runtime.block_on(worker_runtime.close_sessions_for_connection(
                            crate::host_request_context(),
                            &datazen::shared::id::ConnectionId::new(profile_id),
                        ));
                    }
                    outcome
                }
                disconnected => controller.run(disconnected, |id| {
                    worker_session
                        .lock()
                        .is_ok_and(|session| session.connection.as_deref() != Some(id))
                }),
            }
        });
    #[cfg(not(unix))]
    let outcome = {
        drop(request);
        Outcome::Unavailable
    };
    if let Outcome::Removed { id } = &outcome {
        if runtime
            .block_on(retained.invalidate(worker_session, id))
            .is_err()
        {
            tracing::warn!("Could not retire the removed {} connection", "key-value");
        }
        runtime.block_on(worker_runtime.close_sessions_for_connection(
            crate::host_request_context(),
            &datazen::shared::id::ConnectionId::new(id.clone()),
        ));
    }
    let _ = reply.send(outcome);
}

#[cfg(unix)]
pub(super) fn save_filter(
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_delete_repository: &Option<Arc<crate::FileConnectionRepository>>,
    opened_profile: &mut Option<(
        datazen_ui_api::native_sql_close::Owner,
        Arc<crate::store::saved_delete::SavedDeleteTicket>,
    )>,
    object_filter: &mut crate::saved_object_filter_controller::Controller,
    request: datazen_ui_api::native_saved_object_filter::Request,
    reply: std::sync::mpsc::Sender<datazen_ui_api::native_saved_object_filter::Outcome>,
) {
    use datazen_ui_api::native_saved_object_filter::Outcome;
    let (owner, target) = request.scope();
    let target = target.clone();
    let current = worker_session
        .lock()
        .map(|live| object_filter_session(&live));
    let outcome = match (worker_delete_repository.as_deref(), current) {
        (Some(repo), Ok(current)) => {
            let outcome = object_filter.run(repo, opened_profile, current.as_ref(), request);
            if let Outcome::Saved(prefs) = &outcome {
                if target
                    .session
                    .as_ref()
                    .is_some_and(|session| session.connection_id == target.id)
                {
                    if let Ok(mut live) = worker_session.lock() {
                        if object_filter_session(&live) == current {
                            live.object_filter = Some(prefs.clone());
                        }
                    }
                }
            }
            outcome
        }
        _ => Outcome::Unavailable,
    };
    object_filter.deliver(owner, &target, reply, outcome);
}
