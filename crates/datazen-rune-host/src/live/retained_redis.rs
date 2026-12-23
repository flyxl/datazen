//! Owned by the serialized connection worker, never by a widget. Only the
//! foreground mutex is visible to request dispatch and write authorization.
use super::{native_kv, LiveSession};
use datazen_driver_api::ConnectionConfig;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

type Live = Arc<Mutex<LiveSession>>;
const LIMIT: usize = 8;
const UNAVAILABLE: &str = "The live session is unavailable.";

pub(super) fn fingerprint(config: &ConnectionConfig) -> Result<Option<[u8; 32]>, String> {
    if config.database_type != "redis" {
        return Ok(None);
    }
    // Hash the complete saved record, not just its address. Stream it: no
    // duplicate plaintext profile is cached, logged, or sent to the view.
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, config)
        .map_err(|_| "Cannot verify the saved Redis configuration.")?;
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
            (active.redis_config.is_some() && active.connection.as_deref() == Some(id))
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
            (
                active.connection.as_deref() == Some(id),
                active.redis_config,
            )
        };
        if active_same && active_stamp.is_some() && active_stamp != stamp
            || self.parked.get(id).is_some_and(|s| s.redis_config != stamp)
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
                return Err(REOPEN.into());
            }
            previous.generation = generation;
            *live.lock().map_err(|_| UNAVAILABLE)? = previous;
            return Ok(true);
        }
        if let Some(mut previous) = self.parked.remove(id) {
            previous.generation = generation; // kv.1 keeps the original handle epoch
            if !healthy(&previous).await {
                native_kv::release(previous).await;
                return Err(REOPEN.into());
            }
            self.swap(live, previous, true).await?;
            return Ok(true);
        }
        let active_count =
            usize::from(live.lock().map_err(|_| UNAVAILABLE)?.redis_config.is_some());
        if self.parked.len() + active_count >= LIMIT {
            return Err("Eight Redis sessions are open. Disconnect a Redis connection before opening another.".into());
        }
        Ok(false)
    }

    pub(super) async fn install(
        &mut self,
        live: &Live,
        replacement: LiveSession,
    ) -> Result<(), String> {
        self.swap(live, replacement, false).await
    }

    async fn swap(
        &mut self,
        live: &Live,
        replacement: LiveSession,
        from_park: bool,
    ) -> Result<(), String> {
        let mut previous = {
            let mut active = live.lock().map_err(|_| UNAVAILABLE)?;
            if active.redis_config.is_none() {
                // Preserve the existing single atomic SQL-session replacement.
                let prior = std::mem::replace(&mut *active, replacement);
                drop(active);
                debug_assert!(prior.kv.is_none());
                if prior._tunnel.is_some() {
                    close_forwarded(prior).await;
                }
                return Ok(());
            }
            std::mem::take(&mut *active)
        };
        if previous.redis_config.is_some() {
            if let Some(id) = previous.connection.clone() {
                if native_kv::pause_for_retention(&mut previous).await {
                    self.parked.insert(id, previous);
                } else {
                    native_kv::release(previous).await;
                    if from_park {
                        self.parked.insert(
                            replacement.connection.clone().expect("parked Redis owner"),
                            replacement,
                        );
                    } else if let (Some(driver), Some(handle)) =
                        (&replacement.driver, &replacement.handle)
                    {
                        let _ = driver.disconnect(handle.clone()).await;
                    }
                    return Err("Redis foreground work could not be stopped safely. Its session was disconnected; open the desired connection again.".into());
                }
            } else {
                native_kv::release(previous).await;
            }
        } else {
            native_kv::release(previous).await;
        }
        *live.lock().map_err(|_| UNAVAILABLE)? = replacement;
        Ok(())
    }

    pub(super) async fn close(&mut self, live: &Live, id: &str, epoch: u32) {
        if self
            .parked
            .get(id)
            .is_some_and(|s| s.kv.is_some_and(|(_, e)| e == epoch))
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
            (active.kv.is_some() || active._tunnel.is_some()).then(|| std::mem::take(&mut *active))
        });
        if let Some(previous) = active {
            if previous._tunnel.is_some() {
                close_forwarded(previous).await;
            } else {
                native_kv::release(previous).await;
            }
        }
    }
}

async fn close_forwarded(previous: LiveSession) {
    if let (Some(driver), Some(handle)) = (previous.driver, previous.handle) {
        let _ = driver.disconnect(handle).await;
    }
}

const REOPEN: &str = "Could not verify the retained Redis connection. Reopen it to reconnect.";

async fn healthy(previous: &LiveSession) -> bool {
    match (&previous.driver, &previous.handle) {
        (Some(driver), Some(handle)) => tokio::time::timeout(
            std::time::Duration::from_secs(6),
            driver.get_server_info(handle),
        )
        .await
        .is_ok_and(|reply| match reply {
            Ok(_) => true,
            // The server answered on this handle even if INFO is forbidden.
            Err(datazen_driver_api::DriverError::QueryFailed(detail)) => info_acl_reply(&detail),
            Err(_) => false,
        }),
        _ => false,
    }
}

fn info_acl_reply(detail: &str) -> bool {
    detail
        .split(|c: char| c.is_ascii_whitespace() || c == ':')
        .next()
        == Some("NOPERM")
}

pub(super) fn activation(live: &Live, id: &str, epoch: u32) -> Option<u32> {
    let active = live.lock().ok()?;
    (active.connection.as_deref() == Some(id) && active.kv?.1 == epoch).then_some(active.generation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::native_kv::NativeKvDriver::Redis;
    fn owner(id: &str, epoch: u32) -> LiveSession {
        LiveSession {
            connection: Some(id.into()),
            generation: epoch,
            kv: Some((Redis, epoch)),
            redis_config: Some([1; 32]),
            ..Default::default()
        }
    }
    #[test]
    fn only_an_actual_acl_response_proves_a_restricted_handle_is_alive() {
        assert!(info_acl_reply("NOPERM: this user has no permissions"));
        assert!(info_acl_reply("NOPERM this user has no permissions"));
        for rejected in [
            "NOAUTH Authentication required",
            "connection reset",
            "error: NOPERM",
            "NOPERMISSION",
        ] {
            assert!(!info_acl_reply(rejected));
        }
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
