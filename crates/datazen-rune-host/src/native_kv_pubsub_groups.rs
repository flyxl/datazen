//! Bound a Redis group to an exact native database pane and physical session.
use super::{call, tools, LiveSession};
use datazen_driver_api::{ConnectionHandle, DatabaseDriver};
use datazen_ui_api::native_kv::{
    KvPubSubAction, KvPubSubGroup, KvPubSubGroups, KvRead, NativeKvDriver,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

const MAX_SESSION_GROUPS: usize = 8;
const MAX_NAMES: usize = 8;
const OWNER_ERROR: &str = "This Redis subscription pane is no longer active.";

struct Group {
    row: KvPubSubGroup,
    driver_id: String,
}

struct Slot {
    incarnation: u64,
    closed: bool,
    groups: Vec<Group>,
}

#[derive(Default)]
pub(super) struct Groups {
    slots: BTreeMap<u32, Slot>,
    next_id: u64,
}

impl Groups {
    fn admit(&mut self, db: u32, pane: u64, close: bool) -> Result<&mut Slot, String> {
        if pane == 0 {
            return Err(OWNER_ERROR.into());
        }
        let slot = self.slots.entry(db).or_insert_with(|| Slot {
            incarnation: pane,
            closed: false,
            groups: Vec::new(),
        });
        if pane > slot.incarnation && slot.closed && slot.groups.is_empty() {
            slot.incarnation = pane;
            slot.closed = false;
        }
        if pane != slot.incarnation || (slot.closed && !close) {
            return Err(OWNER_ERROR.into());
        }
        if close {
            slot.closed = true;
        }
        Ok(slot)
    }

    pub(super) async fn stop_all(
        &mut self,
        driver: &dyn DatabaseDriver,
        handle: &ConnectionHandle,
    ) -> bool {
        let mut ok = true;
        for slot in self.slots.values_mut() {
            slot.closed = true;
            for group in std::mem::take(&mut slot.groups) {
                ok &= stop(driver, handle, &group.driver_id).await.is_ok();
            }
        }
        if ok {
            self.slots.clear();
        }
        ok
    }
}

async fn active_ids(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
) -> Result<Vec<String>, String> {
    let out = call(driver, handle, "pubsub_list_subscriptions", json!({}))
        .await
        .map_err(|_| "Redis could not verify the active subscriptions.".to_owned())?;
    out["subscriptions"]
        .as_array()
        .ok_or("Invalid Redis subscription list.")?
        .iter()
        .map(|entry| {
            entry["subscriptionId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| "Invalid Redis subscription list.".to_owned())
        })
        .collect()
}

async fn stop(
    driver: &dyn DatabaseDriver,
    handle: &ConnectionHandle,
    id: &str,
) -> Result<(), String> {
    if call(
        driver,
        handle,
        "pubsub_unsubscribe",
        json!({"subscriptionId":id}),
    )
    .await
    .is_ok()
    {
        return Ok(());
    }
    // The driver socket may have ended by itself. Absence from the authoritative
    // list for this exact handle resolves the same cleanup without a second stop.
    if !active_ids(driver, handle)
        .await?
        .iter()
        .any(|active| active == id)
    {
        return Ok(());
    }
    Err("Redis could not confirm subscription cleanup.".into())
}

fn with_owner<T>(
    live: &Arc<Mutex<LiveSession>>,
    request: &KvRead,
    handle: &ConnectionHandle,
    db: u32,
    op: impl FnOnce(&mut Groups) -> Result<T, String>,
) -> Result<T, String> {
    let mut session = live.lock().map_err(|_| OWNER_ERROR.to_string())?;
    if request.db_index != Some(db)
        || session.connection.as_deref() != Some(request.connection_id.as_str())
        || session.kv != Some((NativeKvDriver::Redis, request.session_generation))
        || !session.kv_state.databases.contains(&db)
        || !session
            .handle
            .as_ref()
            .is_some_and(|active| active.pool_id == handle.pool_id && active.id == handle.id)
    {
        return Err(OWNER_ERROR.into());
    }
    op(&mut session.kv_state.pubsub_groups)
}

pub(super) async fn run(
    live: &Arc<Mutex<LiveSession>>,
    request: &KvRead,
    handle: &ConnectionHandle,
    driver: &dyn DatabaseDriver,
    db: u32,
    pane: u64,
    action: &KvPubSubAction,
) -> Result<KvPubSubGroups, String> {
    match action {
        KvPubSubAction::Add { channels, patterns } => {
            let names = |input: &str| -> Vec<String> {
                input
                    .split([',', '\n'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .take(MAX_NAMES + 1)
                    .map(str::to_owned)
                    .collect()
            };
            if channels.len() + patterns.len() > 4096 {
                return Err("Redis subscription input is too long.".into());
            }
            let channels = names(channels);
            let patterns = names(patterns);
            let count = channels.len() + patterns.len();
            if count == 0
                || count > MAX_NAMES
                || channels
                    .iter()
                    .chain(&patterns)
                    .any(|name| name.len() > 256 || name.chars().any(char::is_control))
            {
                return Err(
                    "Enter one to eight channels or patterns, each at most 256 bytes.".into(),
                );
            }
            let id = with_owner(live, request, handle, db, |book| {
                book.admit(db, pane, false)?;
                if book
                    .slots
                    .values()
                    .map(|slot| slot.groups.len())
                    .sum::<usize>()
                    >= MAX_SESSION_GROUPS
                {
                    return Err("Remove a subscription before opening another one.".into());
                }
                book.next_id = book.next_id.checked_add(1).ok_or(OWNER_ERROR)?;
                Ok(book.next_id)
            })?;
            let _ = tools::pubsub_snapshot_groups(&request.connection_id, &[])?;
            let confirmed = call(
                driver,
                handle,
                "pubsub_subscribe",
                json!({"channels":&channels,"patterns":&patterns}),
            )
            .await
            .map_err(|_| {
                "Redis could not subscribe. Check the connection and subscription permissions."
                    .to_owned()
            })?;
            let driver_id = confirmed
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or("Redis did not confirm the subscription.")?;
            let attached = with_owner(live, request, handle, db, |book| {
                let slot = book.admit(db, pane, false)?;
                slot.groups.push(Group {
                    row: KvPubSubGroup {
                        id,
                        channels,
                        patterns,
                    },
                    driver_id: driver_id.into(),
                });
                Ok(())
            });
            if let Err(error) = attached {
                stop(driver, handle, driver_id).await?;
                return Err(error);
            }
        }
        KvPubSubAction::Remove { group } => {
            let driver_id = with_owner(live, request, handle, db, |book| {
                book.admit(db, pane, false)?
                    .groups
                    .iter()
                    .find(|entry| entry.row.id == *group)
                    .map(|entry| entry.driver_id.clone())
                    .ok_or_else(|| "No such subscription in this pane.".into())
            })?;
            stop(driver, handle, &driver_id).await?;
            with_owner(live, request, handle, db, |book| {
                book.admit(db, pane, false)?
                    .groups
                    .retain(|entry| entry.row.id != *group);
                Ok(())
            })?;
        }
        KvPubSubAction::Close => {
            let ids = with_owner(live, request, handle, db, |book| {
                Ok(book
                    .admit(db, pane, true)?
                    .groups
                    .iter()
                    .map(|group| group.driver_id.clone())
                    .collect::<Vec<_>>())
            })?;
            let mut failed = false;
            for id in ids {
                if stop(driver, handle, &id).await.is_err() {
                    failed = true;
                    continue;
                }
                with_owner(live, request, handle, db, |book| {
                    book.admit(db, pane, true)?
                        .groups
                        .retain(|group| group.driver_id != id);
                    Ok(())
                })?;
            }
            if failed {
                return Err("Redis could not confirm cleanup for the closed pane.".into());
            }
            return Ok(KvPubSubGroups {
                groups: Vec::new(),
                messages: tools::pubsub_snapshot_groups(&request.connection_id, &[])?,
            });
        }
        KvPubSubAction::Read => {}
    }
    let active = active_ids(driver, handle).await?;
    let (groups, ids): (_, Vec<String>) = with_owner(live, request, handle, db, |book| {
        let slot = book.admit(db, pane, false)?;
        slot.groups
            .retain(|group| active.contains(&group.driver_id));
        Ok(slot
            .groups
            .iter()
            .map(|group| (group.row.clone(), group.driver_id.clone()))
            .unzip())
    })?;
    let messages = tools::pubsub_snapshot_groups(&request.connection_id, &ids)?;
    Ok(KvPubSubGroups { groups, messages })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_incarnation_cannot_be_revived_and_other_db_stays_open() {
        let mut groups = Groups::default();
        let pane = groups.admit(0, 1, false).unwrap();
        pane.groups.push(Group {
            row: KvPubSubGroup {
                id: 1,
                channels: vec!["fixture".into()],
                patterns: Vec::new(),
            },
            driver_id: "fixture-subscription".into(),
        });
        groups.admit(2, 2, false).unwrap();
        let pane = groups.admit(0, 1, true).unwrap();
        assert!(pane.closed);
        assert_eq!(pane.groups.len(), 1);
        assert!(groups.admit(0, 1, false).is_err());
        assert!(groups.admit(0, 3, false).is_err());
        assert!(!groups.admit(2, 2, false).unwrap().closed);
        groups.admit(0, 1, true).unwrap().groups.clear();
        assert!(!groups.admit(0, 3, false).unwrap().closed);
        assert!(groups.admit(0, 1, true).is_err());
    }
}
