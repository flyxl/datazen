//! Exact owner and physical close for confirmed removal of a saved profile.
use super::{saved_sql_close_owner, LiveSession};
use datazen_ui_api::native_kv::NativeKvDriver;

#[cfg(unix)]
use super::{close_owned_sql, native_kv, Mutex};

pub(super) fn saved_delete_owner(
    live: &LiveSession,
) -> Option<datazen_ui_api::native_sql_close::Owner> {
    use sha2::{Digest, Sha256};

    let Some((NativeKvDriver::Redis, epoch)) = live.kv else {
        return saved_sql_close_owner(live);
    };
    let connection_id = live.connection.clone()?;
    let handle = live.handle.as_ref()?;
    let mut digest = Sha256::new();
    digest.update(b"datazen-native-redis-delete-v1");
    digest.update(live.generation.to_be_bytes());
    digest.update(epoch.to_be_bytes());
    for field in [&connection_id, &handle.id, &handle.pool_id] {
        digest.update((field.len() as u64).to_be_bytes());
        digest.update(field.as_bytes());
    }
    Some(datazen_ui_api::native_sql_close::Owner {
        connection_id,
        session_generation: epoch,
        host_token: format!("{:x}", digest.finalize()),
    })
}

#[cfg(unix)]
pub(super) async fn close_saved_delete_owner(
    live: &Mutex<LiveSession>,
    schemas: &Mutex<std::collections::HashMap<String, datazen_driver_api::TableSchema>>,
    owner: &datazen_ui_api::native_sql_close::Owner,
) -> datazen_ui_api::native_sql_close::Outcome {
    use datazen_ui_api::native_sql_close::Outcome;

    let redis = {
        let Ok(mut session) = live.lock() else {
            return Outcome::Unavailable;
        };
        if saved_delete_owner(&session).as_ref() != Some(owner) {
            return Outcome::Stale;
        }
        session.kv.is_some().then(|| std::mem::take(&mut *session))
    };
    let Some(redis) = redis else {
        return close_owned_sql(live, schemas, owner).await;
    };
    let cleared = schemas.lock().is_ok_and(|mut cache| {
        cache.clear();
        true
    });
    if native_kv::release_confirmed(redis).await && cleared {
        Outcome::Closed
    } else {
        Outcome::DetachedCleanupUnconfirmed
    }
}
