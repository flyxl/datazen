//! One bounded host snapshot at a time, only while the subscribed pane is foreground.
use super::{AppState, DatabaseToolRoute, KvRead, KvReadKind, KvReply, KvTool, TextEdit};
use datazen_ui_api::native_kv::{KvPubSubMessage, KvPubSubSnapshot};
use rune::Tx;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Live {
    pub(super) subscribed: bool,
    pub(super) rows: Vec<KvPubSubMessage>,
    pub(super) filter: TextEdit,
    pub(super) error: Option<String>,
    high_water: u64,
    cleared_through: u64,
    paused: bool,
    due: Option<f64>,
    // Keep the transport slot through navigation until it really completes.
    pending: Option<(KvRead, Option<DatabaseToolRoute>)>,
}

impl Live {
    pub(super) fn pending_id(&self) -> Option<u64> {
        self.pending.as_ref().map(|(r, _)| r.request_id)
    }

    pub(super) fn pause(&mut self) {
        self.paused = true;
        self.hide();
    }

    fn hide(&mut self) {
        self.due = None;
        if let Some((_, owner)) = &mut self.pending {
            *owner = None;
        }
    }

    pub(super) fn manual_reply(&mut self, op: &KvTool, result: &Result<KvReply, String>) {
        match (op, result) {
            (KvTool::Subscribe { .. }, Ok(KvReply::Tool(_))) => {
                self.subscribed = true;
                self.paused = false;
                self.reset_rows();
                self.due = None;
            }
            (KvTool::Unsubscribe, Ok(KvReply::Tool(_))) => {
                self.subscribed = false;
                self.reset_rows();
                self.pause();
            }
            _ => {}
        }
    }

    /// Clear only the local transcript. The host subscription and its bounded
    /// snapshot are untouched; a delayed replay cannot resurrect cleared rows.
    pub(super) fn clear(&mut self) {
        self.cleared_through = self.high_water;
        self.rows.clear();
    }

    pub(super) fn request_refresh(&mut self) {
        if self.subscribed {
            self.paused = false;
            self.error = None;
            self.due = Some(0.0);
        }
    }

    fn reset_rows(&mut self) {
        self.rows.clear();
        self.error = None;
        // Don't lower the cursor on a same-generation subscribe replacement.
        self.cleared_through = self.high_water;
    }

    fn replace_snapshot(&mut self, snapshot: KvPubSubSnapshot) {
        if snapshot.high_water < self.high_water {
            return;
        }
        self.high_water = snapshot.high_water;
        self.rows = snapshot.rows.into_iter()
            .filter(|message| message.id > self.cleared_through)
            .collect();
        self.error = None;
    }

    pub(super) fn receive(&mut self, request: &KvRead, current: Option<&DatabaseToolRoute>, result: Result<KvReply, String>) {
        let Some((expected, owner)) = self.pending.take() else { return };
        if expected != *request || owner.is_none() || owner.as_ref() != current || !self.subscribed || self.paused {
            return;
        }
        match result {
            // The host returns the bounded full snapshot, not a delta. Replace rather
            // than append; identical legitimate publications in one snapshot remain.
            Ok(KvReply::PubSubMessages(snapshot)) => self.replace_snapshot(snapshot),
            other => {
                self.error = Some(other.err().unwrap_or_else(|| "Unexpected Redis messages response.".into()));
                self.pause();
            }
        }
    }
}

pub(crate) fn poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let Some(vm) = &mut state.native_kv else { return false };
    if state.active != crate::types::Section::Workspace
        || state.connect_loading.is_some()
        || state.desktop_connection.as_ref() != Some(&vm.connection_id)
        || state.navigator_value_search_session_generation != Some(vm.session_generation)
        || vm.tools.section != super::tools::Section::PubSub
        || !vm.pubsub.subscribed || vm.pubsub.paused
    {
        vm.pubsub.hide();
        return false;
    }
    let Some(owner) = vm.database_tool_route() else {
        vm.pubsub.hide();
        return false;
    };
    if vm.tools.request.is_some() || vm.pubsub.pending.is_some() {
        tx.wake_after(Duration::from_millis(100));
        return false;
    }
    let due = *vm.pubsub.due.get_or_insert(now + 0.5);
    if now < due {
        tx.wake_after(Duration::from_secs_f64(due - now));
        return false;
    }
    let req = vm.request(KvReadKind::PubSubMessages);
    vm.pubsub.pending = Some((req.clone(), Some(owner)));
    vm.pubsub.due = Some(now + 0.5);
    state.dispatch_kv(req);
    tx.wake_after(Duration::from_millis(100));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route() -> DatabaseToolRoute {
        DatabaseToolRoute { connection: "fixture".into(), generation: 1, pane_id: "db0".into(), view_epoch: 2 }
    }
    fn req(id: u64) -> KvRead {
        KvRead { connection_id: "fixture".into(), session_generation: 1, request_id: id, db_index: Some(0), kind: KvReadKind::PubSubMessages }
    }
    fn ok(s: &str) -> Result<KvReply, String> { Ok(KvReply::Tool(s.into())) }
    pub(super) fn snapshot(high_water: u64, ids: &[u64]) -> KvPubSubSnapshot {
        KvPubSubSnapshot {
            high_water,
            rows: ids.iter().copied().map(|id| KvPubSubMessage {
                id, channel: "same".into(), payload: "same payload".into(), timestamp_ms: id
            }).collect(),
        }
    }

    #[test]
    fn subscription_requires_success_and_snapshots_replace() {
        let mut live = Live::default();
        let op = KvTool::Subscribe { channels: "news".into(), patterns: String::new() };
        live.manual_reply(&op, &Err("ACL".into()));
        assert!(!live.subscribed);
        live.manual_reply(&op, &ok("Subscribed."));
        assert!(live.subscribed);
        for id in 1..=2 {
            let r = req(id);
            live.pending = Some((r.clone(), Some(route())));
            live.receive(&r, Some(&route()), Ok(KvReply::PubSubMessages(snapshot(2, &[1, 2]))));
        }
        assert_eq!(live.rows.iter().map(|r| r.id).collect::<Vec<_>>(), [1, 2]);
        live.manual_reply(&KvTool::Unsubscribe, &ok("Unsubscribed."));
        assert!(!live.subscribed);
        assert!(live.rows.is_empty());
    }
    #[test]
    fn hidden_pending_slot_is_drained_without_paint_and_failure_stops_until_manual_read() {
        let mut live = Live { subscribed: true, ..Default::default() };
        let r = req(1);
        live.pending = Some((r.clone(), Some(route())));
        live.hide();
        assert_eq!(live.pending_id(), Some(1));
        live.receive(&r, Some(&route()), Ok(KvReply::PubSubMessages(snapshot(1, &[1]))));
        assert!(live.pending.is_none() && live.rows.is_empty());
        let r = req(2);
        live.pending = Some((r.clone(), Some(route())));
        live.receive(&r, Some(&route()), Err("lost".into()));
        assert!(live.paused);
        live.request_refresh();
        assert!(!live.paused);
    }
}

#[cfg(test)]
mod clear_tests {
    use super::{tests::snapshot, *};

    #[test]
    fn clear_fences_same_and_older_snapshots_without_hiding_new_duplicate_messages() {
        let mut live = Live::default();
        live.replace_snapshot(snapshot(9, &[3, 6]));
        live.clear();
        live.hide(); // section/DB owner change does not reset the connection watermark
        live.replace_snapshot(snapshot(9, &[3, 6]));
        assert!(live.rows.is_empty());
        live.replace_snapshot(snapshot(11, &[6, 10, 11]));
        assert_eq!(live.rows.iter().map(|row| row.id).collect::<Vec<_>>(), [10, 11]);
        live.replace_snapshot(snapshot(9, &[6]));
        assert_eq!(live.rows.len(), 2);
    }
}
