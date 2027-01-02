//! Actual borrowed HistoryEntryCard uses the same paint and callback machinery.

use super::*;
use datazen_ui::components::history::HistoryEntryAction;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    borrow::Borrow,
    cell::Cell,
    hint::black_box,
};

struct Scene {
    row: HistoryEntryVm,
    name: String,
    borrowed: bool,
    actions: Vec<(HistoryEntryAction, String)>,
    copies: Vec<String>,
}

fn card<E: Borrow<HistoryEntryVm>, N: Into<String>>(
    card: HistoryEntryCard<Scene, E, N>,
    dark: bool,
) -> El {
    card.read_only()
        .can_open(true)
        .selected(true)
        .on_action(|s, action, id| s.actions.push((action, id)))
        .on_copy(|s, id, _| s.copies.push(id))
        .build(dark)
}

fn view(s: &Scene, cx: &mut Cx<Scene>) -> El {
    let dark = cx.system_dark();
    let card = if s.borrowed {
        card(HistoryEntryCard::borrowed(&s.row, &s.name), dark)
    } else {
        card(HistoryEntryCard::new(s.row.clone(), s.name.clone()), dark)
    };
    col().w_full().h_full().padding(16.0).child(card)
}

fn scene(borrowed: bool) -> Scene {
    let mut row = sample_entry();
    row.record.sql = "  SELECT '你好';\n".into();
    row.record.success = false;
    row.record.error_message = Some("executionFailed".into());
    row.rows_affected = None;
    Scene {
        row,
        name: "Borrowed connection".into(),
        borrowed,
        actions: Vec::new(),
        copies: Vec::new(),
    }
}

#[test]
fn borrowed_real_history_row_keeps_paint_text_and_id_actions() {
    for dark in [false, true] {
        let mut old = Runtime::new(scene(false), view, (960.0, 640.0), env(dark));
        let mut new = Runtime::new(scene(true), view, (960.0, 640.0), env(dark));
        let a = old.frame_snapshot(0.0).snapshot;
        let b = new.frame_snapshot(0.0).snapshot;
        assert!(!a.commands.is_empty());
        assert_eq!(a, b);
        for rt in [&mut old, &mut new] {
            for action in ["copy", "open", "favorite", "delete"] {
                let key = format!("history-entry-card-audit-h1-action-{action}");
                let (x, y) = rt.find(&key).expect("real row action");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(0.05);
            }
            assert_eq!(rt.state.copies, ["audit-h1"]);
            assert_eq!(
                rt.state.actions,
                [
                    HistoryEntryAction::Open,
                    HistoryEntryAction::Favorite,
                    HistoryEntryAction::Delete
                ]
                .map(|kind| (kind, "audit-h1".to_owned()))
            );
            assert_eq!(rt.state.row.record.sql, "  SELECT '你好';\n");
        }
    }
}

thread_local! {
    static MEASURE: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

struct Counter;
fn note(bytes: usize) {
    let _ = MEASURE.try_with(|state| {
        if let Some((count, total)) = state.get() {
            state.set(Some((count.saturating_add(1), total.saturating_add(bytes))));
        }
    });
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        note(size);
        unsafe { System.realloc(pointer, layout, size) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

fn measure(run: impl FnOnce() -> El) -> (usize, usize) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            MEASURE.with(|state| state.set(None));
        }
    }
    MEASURE.with(|state| state.set(Some((0, 0))));
    let reset = Reset;
    let tree = black_box(run());
    let result = MEASURE.with(|state| state.get().unwrap());
    drop(reset);
    drop(tree);
    result
}

#[test]
fn borrowed_card_avoids_copying_the_entire_retained_record_before_paint() {
    let mut state = scene(true);
    state.row.record.sql = "SELECT 'long retained statement';".repeat(2_000);
    state.row.record.error_message = Some("retained error".repeat(500));
    // These two paths share the new card painter. The owned path still
    // includes the whole record clone previously required before rendering.
    let owned = || {
        card(
            HistoryEntryCard::new(state.row.clone(), state.name.clone()),
            false,
        )
    };
    let borrowed = || card(HistoryEntryCard::borrowed(&state.row, &state.name), false);
    drop(owned());
    drop(borrowed());
    let old = measure(owned);
    let new = measure(borrowed);
    eprintln!("actual retained-history card ({} SQL bytes): owned={} allocations/{}B borrowed={} allocations/{}B", state.row.record.sql.len(), old.0, old.1, new.0, new.1);
    assert!(old.0 > new.0);
    assert!(old.1 >= new.1 + state.row.record.sql.len());
}
