//! Exact SQL/KV attachment cleanup and saved-owner proofs.
use super::*;

pub(super) fn csv_opened_identity(
    live: &Mutex<LiveSession>,
    choice: &CsvImportChoice,
) -> Result<Option<String>, String> {
    let Some(target) = &choice.bound_table else {
        return Ok(None);
    };
    let current = live.lock().map_err(|_| bound_structure::STALE)?;
    if current.read_only {
        return Err("The CSV import target is read-only.".into());
    }
    if target.connection != choice.connection_id
        || target.table != choice.table
        || target.database != local_db::CATALOG
        || target.schema != local_db::CATALOG
        || bound_structure::resolve(target, &current).is_none()
        || bound_structure::is_view(target, &current)
    {
        return Err(bound_structure::STALE.into());
    }
    current
        .opened_file_identity
        .clone()
        .map(Some)
        .ok_or_else(|| bound_structure::STALE.into())
}

#[cfg(unix)]
pub(super) fn object_filter_session(
    live: &LiveSession,
) -> Option<datazen_ui_api::native_saved_object_filter::Session> {
    Some(datazen_ui_api::native_saved_object_filter::Session {
        connection_id: live.connection.clone()?,
        generation: live.generation,
    })
}

pub(super) fn file_close_owner(
    live: &LiveSession,
) -> Option<datazen_ui_api::native_sql_close::Owner> {
    if !local_db::supports(&live.driver.as_ref()?.driver_type()) {
        return None;
    }
    saved_sql_close_owner(live)
}

pub(super) fn saved_sql_close_owner(
    live: &LiveSession,
) -> Option<datazen_ui_api::native_sql_close::Owner> {
    let owner = QueuedSqlAdmission::snapshot(live)?;
    let connection_id = owner.connection.clone();
    let session_generation = owner.generation;
    let host_token = QueuedSqlAdmission::ExactSql(Some(owner))
        .attachment_digest(b"datazen-native-sql-close-v1")?;
    Some(datazen_ui_api::native_sql_close::Owner {
        connection_id,
        session_generation,
        host_token,
    })
}

/// This runs on the owning worker's FIFO, after earlier admitted work and
/// before any later job can obtain the main attachment.
pub(super) async fn close_owned_sql(
    live: &Mutex<LiveSession>,
    schemas: &Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    owner: &datazen_ui_api::native_sql_close::Owner,
) -> datazen_ui_api::native_sql_close::Outcome {
    use datazen_ui_api::native_sql_close::Outcome;

    let (driver, handle, _tunnel) = {
        let Ok(mut session) = live.lock() else {
            return Outcome::Unavailable;
        };
        if saved_sql_close_owner(&session).as_ref() != Some(owner) {
            return Outcome::Stale;
        }
        let previous = std::mem::take(&mut *session);
        let (Some(driver), Some(handle)) = (previous.driver, previous.handle) else {
            return Outcome::DetachedCleanupUnconfirmed;
        };
        (driver, handle, previous._tunnel)
    };
    let cleared = schemas.lock().is_ok_and(|mut cache| {
        cache.clear();
        true
    });
    if driver.disconnect(handle).await.is_ok() && cleared {
        Outcome::Closed
    } else {
        Outcome::DetachedCleanupUnconfirmed
    }
}

/// Runs after the profile write, on the same FIFO as opens and live requests.
pub(super) async fn retire_edited_connection(
    live: &Arc<Mutex<LiveSession>>,
    schemas: &Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    retained: &mut retained_kv::Sessions,
    id: &str,
) -> bool {
    let was_foreground = live
        .lock()
        .is_ok_and(|session| session.connection.as_deref() == Some(id));
    if retained.invalidate(live, id).await.is_err() {
        tracing::warn!("Could not retire the saved {} connection", "key-value");
    }
    let previous = live.lock().ok().and_then(|mut session| {
        (session.connection.as_deref() == Some(id)).then(|| std::mem::take(&mut *session))
    });
    if let Some(previous) = previous {
        if let (Some(driver), Some(handle)) = (previous.driver, previous.handle) {
            if driver.disconnect(handle).await.is_err() {
                tracing::warn!("Could not close a retired connection");
            }
        }
    }
    if was_foreground {
        if let Ok(mut schemas) = schemas.lock() {
            schemas.clear();
        }
    }
    was_foreground
}

pub(super) fn open_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_data_dir: &Path,
    registry: &DriverRegistry,
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    worker_service: &ConnectionService,
    worker_profiles: &crate::backend::HostProfiles,
    retained: &mut retained_kv::Sessions,
    index_attachment_revision: &mut Option<(String, u32, u64)>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read: &mut retained_time_display::Worker,
    #[cfg(unix)] worker_delete_repository: &Option<Arc<crate::FileConnectionRepository>>,
    #[cfg(unix)] opened_profile: &mut Option<(
        datazen_ui_api::native_sql_close::Owner,
        Arc<crate::store::saved_delete::SavedDeleteTicket>,
    )>,
    #[cfg(unix)] opened_other_delete_profile: &mut Option<(
        datazen_ui_api::native_sql_close::Owner,
        Arc<crate::store::saved_delete::SavedDeleteTicket>,
    )>,
    #[cfg(unix)] worker_delete_owner: &Arc<Mutex<Option<datazen_ui_api::native_sql_close::Owner>>>,
    #[cfg(unix)] object_filter: &mut crate::saved_object_filter_controller::Controller,
    #[cfg(unix)] recent: &mut kv_recent::Recent,
    generation: u32,
    id: String,
) -> HostAnswer {
    *index_attachment_revision = None;
    let index_revision = worker_profiles.revision_of(&id);
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read.clear();
    let id_for_answer = id.clone();
    #[cfg(unix)]
    let bound_config = worker_delete_repository.as_ref().and_then(|repo| {
        let (ticket, config) = repo
            .open_with_saved_revision(&crate::host_connection_scope(), &id)
            .ok()
            .flatten()?;
        let driver = runtime.block_on(registry.get(&config.database_type))?;
        (driver.driver_category() == datazen_driver_api::DriverCategory::Sql
            || (datazen_driver_api::driver_is_key_value(&driver.driver_type())
                && !repo.kv_recent_default_eligible()))
        .then_some((ticket, config))
    });
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    let bound_config = worker_delete_repository
        .as_ref()
        .and_then(|repo| {
            let (ticket, config) = repo
                .report_open_with_saved_revision(&crate::host_connection_scope(), &id)
                .ok()
                .flatten()?;
            let driver = runtime.block_on(registry.get(&config.database_type))?;
            driver
                .supports_retained_report()
                .then_some((ticket, config))
        })
        .or(bound_config);
    #[cfg(unix)]
    let (catalog, opened, recent_storage) = match bound_config {
        Some((ticket, config)) => (
            runtime.block_on(open_connection_config(
                Some(worker_runtime),
                worker_data_dir,
                registry,
                worker_session,
                worker_schemas,
                retained,
                &id,
                generation,
                config,
            )),
            Some(Arc::new(ticket)),
            kv_recent::Storage::SessionOnly,
        ),
        None => {
            let eligible = worker_delete_repository
                .as_ref()
                .filter(|repo| repo.kv_recent_default_eligible());
            match eligible.and_then(|repo| {
                repo.read_kv_recent_profile(&id)
                    .ok()
                    .map(|(config, revision, ticket)| (Arc::clone(repo), config, revision, ticket))
            }) {
                Some((repo, config, revision, ticket)) => (
                    runtime.block_on(open_connection_config(
                        Some(worker_runtime),
                        worker_data_dir,
                        registry,
                        worker_session,
                        worker_schemas,
                        retained,
                        &id,
                        generation,
                        config,
                    )),
                    Some(ticket),
                    kv_recent::Storage::Opened { repo, revision },
                ),
                None => (
                    runtime.block_on(open_connection(
                        Some(worker_runtime),
                        worker_service,
                        worker_data_dir,
                        registry,
                        worker_session,
                        worker_schemas,
                        retained,
                        &id,
                        generation,
                    )),
                    None,
                    if eligible.is_some() {
                        kv_recent::Storage::Unavailable
                    } else {
                        kv_recent::Storage::SessionOnly
                    },
                ),
            }
        }
    };
    #[cfg(not(unix))]
    let catalog = runtime.block_on(open_connection(
        Some(worker_runtime),
        worker_service,
        worker_data_dir,
        registry,
        worker_session,
        worker_schemas,
        retained,
        &id,
        generation,
    ));
    if catalog.is_ok() && index_revision == worker_profiles.revision_of(&id_for_answer) {
        *index_attachment_revision = Some((id_for_answer.clone(), generation, index_revision));
    }
    #[cfg(unix)]
    if catalog.is_ok() {
        recent.activated(recent_storage);
        // The handle was connected with the config read from
        // this very ticket. A post-open check only detects
        // invalidation; it does not infer provenance by path.
        let attachment = worker_session.lock().ok().and_then(|session| {
            if session.generation != generation {
                return None;
            }
            let owner = saved_delete_owner(&session)?;
            Some((owner, file_close_owner(&session).is_some()))
        });
        #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
        if let Ok(mut session) = worker_session.lock() {
            session.opened_report_profile = opened
                .as_ref()
                .filter(|ticket| {
                    session.retained_report_source.is_some()
                        && QueuedSqlAdmission::snapshot(&session).is_some_and(|owner| {
                            owner.generation == generation && owner.connection == id_for_answer
                        })
                        && worker_delete_repository.as_ref().is_some_and(|repo| {
                            repo.report_open_ticket_current(&crate::host_connection_scope(), ticket)
                                .unwrap_or(false)
                        })
                })
                .cloned();
        }
        let bound = opened
            .zip(attachment)
            .and_then(|(ticket, (owner, file_source))| {
                let repo = worker_delete_repository.as_ref()?;
                let identical = repo
                    .saved_delete_ticket_current(&crate::host_connection_scope(), &ticket)
                    .ok()?;
                (identical && owner.connection_id == id_for_answer).then_some((
                    owner,
                    ticket,
                    file_source,
                ))
            });
        *opened_profile = None;
        *opened_other_delete_profile = None;
        if let Some((owner, ticket, file_source)) = bound {
            if file_source {
                *opened_profile = Some((owner, ticket));
            } else {
                *opened_other_delete_profile = Some((owner, ticket));
            }
        }
        if let Ok(mut advertised) = worker_delete_owner.lock() {
            *advertised = opened_profile
                .as_ref()
                .or(opened_other_delete_profile.as_ref())
                .map(|(owner, _)| owner.clone());
        }
    }
    #[cfg(unix)]
    {
        let current = worker_session
            .lock()
            .ok()
            .and_then(|live| object_filter_session(&live));
        object_filter.retire_if_changed(current.as_ref());
    }
    Deliver(AdapterDelivery::ConnectionOpened {
        generation,
        id: id_for_answer,
        catalog,
    })
}

pub(super) fn close_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read: &mut retained_time_display::Worker,
    request: datazen_ui_api::native_sql_close::Request,
    reply: std::sync::mpsc::Sender<datazen_ui_api::native_sql_close::Outcome>,
) {
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read.clear();
    let owns_attachment = worker_session
        .lock()
        .is_ok_and(|session| saved_sql_close_owner(&session).as_ref() == Some(&request.owner));
    if owns_attachment {
        runtime.block_on(live_table_transaction::retire_connection(
            worker_runtime,
            worker_session,
            &request.owner.connection_id,
        ));
    }
    let outcome = runtime.block_on(close_owned_sql(
        worker_session,
        worker_schemas,
        &request.owner,
    ));
    let _ = reply.send(outcome);
}

pub(super) fn retire_delivery(
    runtime: &tokio::runtime::Runtime,
    worker_runtime: &Arc<RuntimeConnectionUseCases>,
    worker_session: &Arc<Mutex<LiveSession>>,
    worker_schemas: &Arc<Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>>,
    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    retained_time_read: &mut retained_time_display::Worker,
    retained: &mut retained_kv::Sessions,
    index_attachment_revision: &mut Option<(String, u32, u64)>,
    id: String,
) {
    runtime.block_on(live_table_transaction::retire_connection(
        worker_runtime,
        worker_session,
        &id,
    ));
    let detached = runtime.block_on(retire_edited_connection(
        worker_session,
        worker_schemas,
        retained,
        &id,
    ));
    if detached {
        *index_attachment_revision = None;
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        retained_time_read.clear();
    }
    runtime.block_on(worker_runtime.close_sessions_for_connection(
        crate::host_request_context(),
        &datazen::shared::id::ConnectionId::new(id),
    ));
}
