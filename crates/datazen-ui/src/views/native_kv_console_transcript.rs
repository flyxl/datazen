//! Ephemeral, pane-owned console results. Never store submitted commands or raw errors.
use super::{KvReply, KvWorkbench};
use datazen_ui_api::native_kv::KvConsoleResult;
use rune::{col, text, tok::Theme, El};
use std::collections::LinkedList;

// Linked nodes release their allocation on each eviction, including parked panes.
const NODE_COST: usize = std::mem::size_of::<(u64, Box<str>)>() + 2 * std::mem::size_of::<usize>();
const GROUP_LIMIT: usize = 20;
const PANE_LIMIT: usize = 32 * 1024;
const WORKBENCH_LIMIT: usize = 256 * 1024;
const ENTRY_LIMIT: usize = 2048;
pub(super) const LATEST: &str = "\0redis-console-result";
const FAILED: &str = "Console request was not completed.";
const READ_FAILED: &str = "Redis read failed.";
const REJECTED: &str = "This console accepts approved read-only commands only.";

#[derive(Default)]
pub(super) struct State {
    groups: LinkedList<(u64, Box<str>)>,
    bytes: usize,
}

impl State {
    pub(super) fn latest(&self) -> &str {
        self.groups.back().map_or("", |(_, s)| s.as_ref())
    }
    fn pop(&mut self) {
        if let Some((_, s)) = self.groups.pop_front() {
            self.bytes -= s.len() + NODE_COST;
        }
    }
    fn push(&mut self, id: u64, value: String) {
        self.bytes += value.len() + NODE_COST;
        self.groups.push_back((id, value.into_boxed_str()));
        while self.bytes > PANE_LIMIT || self.groups.len() > GROUP_LIMIT {
            self.pop();
        }
    }
}

fn display(count: usize, reply: Result<KvReply, String>) -> String {
    let Ok(KvReply::Console(results)) = reply else {
        return FAILED.into();
    };
    if matches!(results.as_slice(), [KvConsoleResult::Rejected]) {
        return REJECTED.into();
    }
    if !(1..=8).contains(&count) || results.len() != count {
        return FAILED.into();
    }
    let mut output = String::new();
    for (index, result) in results.into_iter().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        if count > 1 {
            output.push_str(&format!("{}. ", index + 1));
        }
        match result {
            KvConsoleResult::ReadFailed => output.push_str(READ_FAILED),
            KvConsoleResult::Rejected => output.push_str(REJECTED),
            KvConsoleResult::Success { text, truncated } => {
                let mut end = text.len().min(ENTRY_LIMIT);
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                if text.is_empty() {
                    output.push_str("(empty result)");
                }
                output.push_str(&text[..end]);
                if truncated || end < text.len() {
                    output.push_str(" … [truncated]");
                }
            }
        }
    }
    output
}

pub(super) fn record(vm: &mut KvWorkbench, id: u64, count: usize, reply: Result<KvReply, String>) {
    vm.pane.transcript.push(id, display(count, reply));
    // Oldest request first, across both foreground and parked database panes.
    loop {
        let states = std::iter::once((None, &vm.pane.transcript))
            .chain(vm.parked.iter().map(|(db, p)| (Some(*db), &p.transcript)));
        let mut total = 0;
        let mut oldest: Option<(u64, Option<u32>)> = None;
        for (db, state) in states {
            total += state.bytes;
            if let Some((first, _)) = state.groups.front() {
                if oldest.is_none_or(|(previous, _)| *first < previous) {
                    oldest = Some((*first, db));
                }
            }
        }
        if total <= WORKBENCH_LIMIT {
            break;
        }
        match oldest {
            Some((_, Some(db))) => vm.parked.get_mut(&db).unwrap().transcript.pop(),
            Some((_, None)) => vm.pane.transcript.pop(),
            None => break,
        }
    }
    vm.tools.output = LATEST.into();
    vm.tools.remember_console_result();
}

pub(super) fn view(vm: &KvWorkbench, theme: Theme) -> El {
    let mut scroll = col()
        .key("native-kv-console-output-scroll")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .gap(4.0)
        .px(12.0)
        .py(8.0)
        .scroll(rune::ScrollSpec { stick_bottom: true });
    let other = if vm.tools.request.is_some() {
        "Working…"
    } else if vm.tools.output == LATEST {
        ""
    } else {
        vm.tools.output.as_str()
    };
    let groups = &vm.pane.transcript.groups;
    for (index, (id, group)) in groups.iter().enumerate() {
        let key = if other.is_empty() && index + 1 == groups.len() {
            "native-kv-tool-output".to_owned()
        } else {
            format!("native-kv-console-group-{id}")
        };
        scroll = scroll.child(text(group.to_string()).key(key).color(theme.text).wrap());
    }
    if groups.is_empty() && other.is_empty() {
        scroll = scroll.child(
            text("Welcome to the Redis command console")
                .key("native-kv-console-empty")
                .color(theme.text)
                .wrap(),
        );
    }
    if !other.is_empty() || groups.is_empty() {
        // Keep the existing empty output node and key for current accessibility
        // and automation consumers without reporting a fabricated result.
        scroll = scroll.child(
            text(other.to_owned())
                .key("native-kv-tool-output")
                .color(theme.text)
                .wrap(),
        );
    }
    scroll
}

#[cfg(test)]
mod tests {
    use super::super::{DatabasePane, KvReadKind, KvTool, NativeKvDriver};
    use super::*;

    fn good(s: &str) -> KvConsoleResult {
        KvConsoleResult::Success {
            text: s.to_owned(),
            truncated: false,
        }
    }

    #[test]
    fn typed_only_ordered_mixed_unicode_and_errors() {
        let r = Ok(KvReply::Console(vec![
            good("first"),
            KvConsoleResult::ReadFailed,
            good("最后"),
        ]));
        assert_eq!(display(3, r), "1. first\n2. Redis read failed.\n3. 最后");
        assert_eq!(
            display(2, Ok(KvReply::Console(vec![good("secret")]))),
            FAILED
        );
        assert_eq!(display(1, Err("secret driver error".into())), FAILED);
        assert_eq!(display(1, Ok(KvReply::Tool("wrong shape".into()))), FAILED);
        let v = display(1, Ok(KvReply::Console(vec![good(&"库".repeat(1500))])));
        assert!(v.ends_with(" … [truncated]"));
        assert!(v.len() <= ENTRY_LIMIT + " … [truncated]".len());
    }

    #[test]
    fn local_read_only_rejection_has_safe_and_actionable_copy() {
        assert_eq!(
            display(1, Ok(KvReply::Console(vec![KvConsoleResult::Rejected]))),
            REJECTED
        );
        assert_eq!(
            display(3, Ok(KvReply::Console(vec![KvConsoleResult::Rejected]))),
            REJECTED
        );
        assert!(!REJECTED.contains("SET") && !REJECTED.contains("native-key"));
    }

    #[test]
    fn evicts_old_groups_and_releases_parked_payloads_under_global_limit() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 1);
        for id in 0..25 {
            record(&mut vm, id, 1, Ok(KvReply::Console(vec![good("ok")])));
        }
        assert_eq!(vm.pane.transcript.groups.front().unwrap().0, 5);
        let mut id = 25;
        for db in 0..14 {
            for _ in 0..20 {
                id += 1;
                record(
                    &mut vm,
                    id,
                    1,
                    Ok(KvReply::Console(vec![good(&"x".repeat(2000))])),
                );
                assert!(vm.pane.transcript.bytes <= PANE_LIMIT);
                assert!(
                    vm.pane.transcript.bytes
                        + vm.parked
                            .values()
                            .map(|p| p.transcript.bytes)
                            .sum::<usize>()
                        <= WORKBENCH_LIMIT
                );
            }
            let old = std::mem::replace(&mut vm.pane, DatabasePane::new(Some(db + 1)));
            vm.parked.insert(db, old);
        }
        assert!(vm.parked[&0].transcript.groups.is_empty());
        assert!(!vm.parked[&13].transcript.groups.is_empty());
    }

    #[test]
    fn rejects_wrong_generation_and_drops_on_suspend() {
        let mut vm = KvWorkbench::new(NativeKvDriver::Redis, "owner".into(), 4);
        let request = vm.request(KvReadKind::Tool(KvTool::Console("GET synthetic".into())));
        vm.tools.request = Some(request.request_id);
        let mut wrong = request.clone();
        wrong.session_generation -= 1;
        vm.receive(wrong, Ok(KvReply::Console(vec![good("wrong")])));
        assert!(vm.pane.transcript.groups.is_empty());
        vm.receive(request.clone(), Ok(KvReply::Console(vec![good("right")])));
        vm.receive(request, Ok(KvReply::Console(vec![good("late")])));
        assert_eq!(vm.pane.transcript.latest(), "right");
        vm.suspend_connection();
        assert!(vm.pane.transcript.groups.is_empty());
    }
}
