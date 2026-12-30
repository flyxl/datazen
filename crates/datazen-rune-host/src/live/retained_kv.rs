//! Owned by the serialized connection worker, never by a widget. Only the
//! foreground mutex is visible to request dispatch and write authorization.
use super::{native_kv, LiveSession};
use datazen_driver_api::ConnectionConfig;
use datazen_driver_bundle::{key_value::NAME as ENGINE, operations as ops};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

type Live = Arc<Mutex<LiveSession>>;
const LIMIT: usize = 8;
const UNAVAILABLE: &str = "The live session is unavailable.";

pub(super) fn fingerprint(config: &ConnectionConfig) -> Result<Option<[u8; 32]>, String> {
    if !ops::key_value(&config.database_type) {
        return Ok(None);
    }
    // Hash the complete saved record, not just its address. Stream it: no
    // duplicate plaintext profile is cached, logged, or sent to the view.
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, config)
        .map_err(|_| format!("Cannot verify the saved {ENGINE} configuration."))?;
    Ok(Some(digest.finalize().into()))
}

#[derive(Default)]
pub(super) struct Sessions {
    parked: BTreeMap<String, LiveSession>,
}

impl Sessions {
    pub(super) async fn invalidate(&mut self, live: &Live, id: &str) -> Result<(), String> {
        let active = {
            let mut active = live.lock().map_err(|_| UNAVAILABLE)?;
            (active.kv_config.is_some() && active.connection.as_deref() == Some(id))
                .then(|| std::mem::take(&mut *active))
        };
        if let Some(previous) = active {
            native_kv::release(previous).await;
        }
        if let Some(previous) = self.parked.remove(id) {
            native_kv::release(previous).await;
        }
        Ok(())
    }

    pub(super) async fn prepare(
        &mut self,
        live: &Live,
        id: &str,
        generation: u32,
        stamp: Option<[u8; 32]>,
    ) -> Result<bool, String> {
        let (active_same, active_stamp) = {
            let active = live.lock().map_err(|_| UNAVAILABLE)?;
            (active.connection.as_deref() == Some(id), active.kv_config)
        };
        if active_same && active_stamp.is_some() && active_stamp != stamp
            || self.parked.get(id).is_some_and(|s| s.kv_config != stamp)
        {
            self.invalidate(live, id).await?;
        }
        let Some(stamp) = stamp else {
            return Ok(false);
        };
        if active_same && active_stamp == Some(stamp) {
            // Hide the old activation under the same lock that search
            // admission uses, before any await. Reject old jobs via their
            // captured activation; retire their reservations here.
            let mut previous = {
                let mut active = live.lock().map_err(|_| UNAVAILABLE)?;
                std::mem::take(&mut *active)
            };
            if !native_kv::pause_for_retention(&mut previous).await || !healthy(&previous).await {
                native_kv::release(previous).await;
                return Err(reopen());
            }
            previous.generation = generation;
            *live.lock().map_err(|_| UNAVAILABLE)? = previous;
            return Ok(true);
        }
        if let Some((parked_id, mut previous)) = self.parked.remove_entry(id) {
            previous.generation = generation;
            if !healthy(&previous).await {
                native_kv::release(previous).await;
                return Err(reopen());
            }
            self.swap(live, previous, Some(parked_id)).await?;
            return Ok(true);
        }
        let active_count = usize::from(live.lock().map_err(|_| UNAVAILABLE)?.kv_config.is_some());
        if self.parked.len() + active_count >= LIMIT {
            return Err(format!("Eight {ENGINE} sessions are open. Disconnect a {ENGINE} connection before opening another."));
        }
        Ok(false)
    }

    pub(super) async fn install(
        &mut self,
        live: &Live,
        replacement: LiveSession,
    ) -> Result<(), String> {
        self.swap(live, replacement, None).await
    }

    async fn swap(
        &mut self,
        live: &Live,
        replacement: LiveSession,
        parked_id: Option<String>,
    ) -> Result<(), String> {
        let mut previous = {
            let mut active = live.lock().map_err(|_| UNAVAILABLE)?;
            if active.kv_config.is_none() {
                // Preserve the existing single atomic SQL-session replacement.
                let prior = std::mem::replace(&mut *active, replacement);
                drop(active);
                debug_assert!(prior.kv_epoch.is_none());
                if prior._tunnel.is_some() {
                    disconnect(prior).await;
                }
                return Ok(());
            }
            std::mem::take(&mut *active)
        };
        // Only a retained owner reaches this point. If pausing fails, the
        // requested session must go back under the exact key we removed.
        match previous.connection.clone() {
            Some(id) if native_kv::pause_for_retention(&mut previous).await => {
                self.parked.insert(id, previous);
            }
            Some(_) => {
                native_kv::release(previous).await;
                if let Some(id) = parked_id {
                    self.parked.insert(id, replacement);
                } else {
                    disconnect(replacement).await;
                }
                return Err(format!("{ENGINE} foreground work could not be stopped safely. Its session was disconnected; open the desired connection again."));
            }
            None => native_kv::release(previous).await,
        }
        *live.lock().map_err(|_| UNAVAILABLE)? = replacement;
        Ok(())
    }

    pub(super) async fn close(&mut self, live: &Live, id: &str, epoch: u32) {
        if self
            .parked
            .get(id)
            .is_some_and(|s| s.kv_epoch == Some(epoch))
        {
            if let Some(previous) = self.parked.remove(id) {
                native_kv::release(previous).await;
            }
        } else {
            native_kv::close(live, id, epoch).await;
        }
    }

    pub(super) async fn shutdown(&mut self, live: &Live) {
        for (_, previous) in std::mem::take(&mut self.parked) {
            native_kv::release(previous).await;
        }
        let active = live.lock().ok().and_then(|mut active| {
            (active.kv_epoch.is_some() || active._tunnel.is_some())
                .then(|| std::mem::take(&mut *active))
        });
        if let Some(previous) = active {
            if previous._tunnel.is_some() {
                disconnect(previous).await;
            } else {
                native_kv::release(previous).await;
            }
        }
    }
}

async fn disconnect(previous: LiveSession) {
    if let (Some(driver), Some(handle)) = (previous.driver, previous.handle) {
        let _ = driver.disconnect(handle).await;
    }
}

fn reopen() -> String {
    format!("Could not verify the retained {ENGINE} connection. Reopen it to reconnect.")
}

async fn healthy(previous: &LiveSession) -> bool {
    match (&previous.driver, &previous.handle) {
        (Some(driver), Some(handle)) => tokio::time::timeout(
            std::time::Duration::from_secs(6),
            datazen_driver_bundle::key_value::inspection::responsive(driver.as_ref(), handle),
        )
        .await
        .unwrap_or(false),
        _ => false,
    }
}

pub(super) fn lease(live: &Live, id: &str, opened: Option<u32>) -> Option<u32> {
    let active = live.lock().ok()?;
    (opened.is_none_or(|generation| generation == active.generation)
        && active.connection.as_deref() == Some(id)
        && active.kv_config.is_some()
        && active.is_open())
    .then_some(active.kv_epoch?)
}

pub(super) fn activation(live: &Live, id: &str, epoch: u32) -> Option<u32> {
    let active = live.lock().ok()?;
    active.has_kv_epoch(id, epoch).then_some(active.generation)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn owner(id: &str, epoch: u32) -> LiveSession {
        LiveSession {
            connection: Some(id.into()),
            generation: epoch,
            kv_epoch: Some(epoch),
            kv_config: Some([1; 32]),
            ..Default::default()
        }
    }
    #[test]
    fn retaining_an_owner_record_alone_cannot_prove_liveness() {
        assert!(!futures_executor::block_on(healthy(&owner("offline", 1))));
    }

    #[test]
    fn failed_pause_restores_only_the_previously_parked_replacement() {
        futures_executor::block_on(async {
            for retained in [true, false] {
                // An owner without a handle cannot safely pause its work.
                let live = Arc::new(Mutex::new(owner("active", 5)));
                let mut sessions = Sessions::default();
                sessions
                    .parked
                    .insert("unrelated".into(), owner("unrelated", 2));
                let mut next = owner("next", 6);
                next.generation = 12;
                let parked = retained.then(|| "next".to_owned());
                let result = sessions.swap(&live, next, parked).await;
                assert!(result.is_err());
                assert_eq!(activation(&live, "active", 5), None);
                assert_eq!(activation(&live, "next", 6), None);
                assert_eq!(sessions.parked["unrelated"].generation, 2);
                assert_eq!(sessions.parked.len(), 1 + usize::from(retained));
                let saved = sessions.parked.get("next");
                assert_eq!(saved.map(|s| s.generation), retained.then_some(12));
                assert_eq!(saved.and_then(|s| s.kv_epoch), retained.then_some(6));
            }
        });
    }

    #[test]
    fn exact_close_and_capacity_never_evict_another_owner() {
        futures_executor::block_on(async {
            let live = Arc::new(Mutex::new(owner("a", 1)));
            let mut sessions = Sessions::default();
            for n in 1..LIMIT {
                let id = format!("parked-{n}");
                sessions.parked.insert(id.clone(), owner(&id, 12));
            }
            assert!(sessions
                .prepare(&live, "new", 99, Some([1; 32]))
                .await
                .is_err());
            sessions.close(&live, "parked-1", 4).await;
            assert_eq!(sessions.parked.len(), LIMIT - 1);
            sessions.close(&live, "parked-1", 12).await;
            assert_eq!(sessions.parked.len(), LIMIT - 2);
            assert_eq!(activation(&live, "a", 1), Some(1));
            assert_eq!(activation(&live, "a", 12), None);
            assert!(sessions
                .prepare(&live, "a", 7, Some([1; 32]))
                .await
                .is_err());
            assert_eq!(activation(&live, "a", 1), None);
            assert!(!sessions
                .prepare(&live, "a", 8, Some([2; 32]))
                .await
                .unwrap());
            assert_eq!(activation(&live, "a", 1), None);
        });
    }
}
