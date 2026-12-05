//! One bounded host snapshot at a time, only while the subscribed pane is foreground.
use super::{AppState, DatabaseToolRoute, KvRead, KvReadKind, KvReply, KvTool};
use rune::Tx;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Live {
    pub(super) subscribed: bool,
    pub(super) output: Option<String>,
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
                self.output = None;
                self.due = None;
            }
            (KvTool::Unsubscribe, Ok(KvReply::Tool(_))) => {
                self.subscribed = false;
                self.output = None;
                self.pause();
            }
            (KvTool::Messages, Ok(KvReply::Tool(snapshot))) => {
                self.output = Some(snapshot.clone());
                self.paused = false;
            }
            _ => {}
        }
    }

    pub(super) fn receive(&mut self, request: &KvRead, current: Option<&DatabaseToolRoute>, result: Result<KvReply, String>) {
        let Some((expected, owner)) = self.pending.take() else { return };
        if expected != *request || owner.is_none() || owner.as_ref() != current || !self.subscribed || self.paused {
            return;
        }
        match result {
            // The host returns the bounded full snapshot, not a delta. Replace rather
            // than append; identical legitimate publications in one snapshot remain.
            Ok(KvReply::Tool(snapshot)) => self.output = Some(snapshot),
            other => {
                self.output = Some(other.err().unwrap_or_else(|| "Unexpected Redis messages response.".into()));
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
    let req = vm.request(KvReadKind::Tool(KvTool::Messages));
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
        KvRead { connection_id: "fixture".into(), session_generation: 1, request_id: id, db_index: Some(0), kind: KvReadKind::Tool(KvTool::Messages) }
    }
    fn ok(s: &str) -> Result<KvReply, String> { Ok(KvReply::Tool(s.into())) }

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
            live.receive(&r, Some(&route()), ok("two legitimate identical publications"));
        }
        assert_eq!(live.output.as_deref(), Some("two legitimate identical publications"));
        live.manual_reply(&KvTool::Unsubscribe, &ok("Unsubscribed."));
        assert!(!live.subscribed);
        assert!(live.output.is_none());
    }
    #[test]
    fn hidden_pending_slot_is_drained_without_paint_and_failure_stops_until_manual_read() {
        let mut live = Live { subscribed: true, ..Default::default() };
        let r = req(1);
        live.pending = Some((r.clone(), Some(route())));
        live.hide();
        assert_eq!(live.pending_id(), Some(1));
        live.receive(&r, Some(&route()), ok("late"));
        assert!(live.pending.is_none() && live.output.is_none());
        let r = req(2);
        live.pending = Some((r.clone(), Some(route())));
        live.receive(&r, Some(&route()), Err("lost".into()));
        assert!(live.paused);
        live.manual_reply(&KvTool::Messages, &ok("recovered"));
        assert!(!live.paused);
    }
}
