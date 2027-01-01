//! Actual single-column save must not clone the large untouched settings.
//! During the verified before/after optimization the former fragment allocated
//! 3,611,929 bytes vs 3,104 for this actual path; no old implementation is kept.
//! No claim about whole UI frame or Host I/O performance.
use super::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

thread_local! {
    static MEASURE: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}
struct Count;
fn record(bytes: usize) {
    if MEASURE.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCS.try_with(|count| count.set(count.get().saturating_add(1)));
        let _ = BYTES.try_with(|count| count.set(count.get().saturating_add(bytes)));
    }
}
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
}
#[global_allocator]
static ALLOCATOR: Count = Count;

fn measured<T>(run: impl FnOnce() -> T) -> (T, usize, usize) {
    ALLOCS.with(|v| v.set(0));
    BYTES.with(|v| v.set(0));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            MEASURE.with(|v| v.set(false));
        }
    }
    MEASURE.with(|v| v.set(true));
    let reset = Reset;
    let result = run();
    drop(reset);
    (result, ALLOCS.with(Cell::get), BYTES.with(Cell::get))
}

#[test]
fn actual_presentation_cache_key_hit_allocation_baseline() {
    use datazen_ui::support::value_presentation::contracts::ColumnSource;
    use datazen_ui::support::value_presentation::presentation_plan::{
        compute_presentation_plan_cache_key, PresentationPlanCacheKeyInput, PresentationPlanColumn,
    };

    // Same warmed source/config/locale and 200 columns, as in the live
    // hook's cache hit. Prepare the input and the previous key outside
    // measurement. This measures only the actual key builder/comparison,
    // not grid poll, input Vec construction, or renderer/plan execution.
    let names: Vec<_> = (0..200)
        .map(|i| format!("fixture_column_{i:03}_long_name"))
        .collect();
    let columns = names
        .iter()
        .enumerate()
        .map(|(i, name)| PresentationPlanColumn {
            name,
            data_type: match i % 5 {
                0 => Some("timestamptz"),
                1 => Some("numeric(12,2)"),
                2 => Some("text"),
                3 => None,
                _ => Some(""),
            },
            cell_type: None,
            hints: None,
        })
        .collect();
    let input = PresentationPlanCacheKeyInput {
        source: Some(ColumnSource {
            connection_id: "fixture-connection",
            database: Some(""),
            namespace: None,
            table: "fixture_table",
            column: "",
        }),
        columns,
        config_revision: 11,
        contribution_revision: 3,
        locale: "en-US",
        local_time_zone: "Asia/Shanghai",
        columns_revision: None,
    };
    let previous = compute_presentation_plan_cache_key(&input);
    let (equal, count, bytes) =
        measured(|| black_box(compute_presentation_plan_cache_key(black_box(&input)) == previous));
    assert!(equal, "the real warmed key must not invalidate the plan");
    assert!(
        count > 0 && bytes > 0,
        "record the current real JSON cache cost"
    );
    eprintln!(
        "actual legacy presentation key hit (200 columns): {count} allocations/{bytes} bytes"
    );
}

#[test]
fn saving_one_column_does_not_clone_large_untouched_settings() {
    let source = source_base();
    let column = "epoch_ms";
    let override_value = ColumnPresentationOverride::Raw;
    let mut stored =
        datazen_ui::support::value_presentation::settings::default_value_presentation_settings();
    stored
        .extra
        .insert("largeUntouched".into(), json!("x".repeat(256 * 1024)));
    stored.column_overrides = Some(
        (0..199)
            .map(|i| (key_for(&format!("other-{i}")), custom_ms()))
            .collect(),
    );
    let mut session = ColumnPresentationSession::new();
    let mut payload = None;
    // Actual production save including validation, optimistic session write,
    // direct validated override serialization and success cleanup. No Host I/O
    // is included in this local allocation measurement.
    let (_, new_allocs, new_bytes) = measured(|| {
        let mut persist = |validated: &ColumnPresentationOverride| {
            payload = Some(serde_json::to_value(validated).map_err(|_| ())?);
            Ok(())
        };
        let mut input = SaveColumnOverrideInput {
            stored: &stored,
            source: Some(source),
            column_name: column,
            override_value: &override_value,
            session: &mut session,
            persist: &mut persist,
        };
        datazen_ui::support::value_presentation::column_overrides::save_column_override(&mut input)
            .unwrap();
    });
    assert_eq!(payload, Some(json!({"mode":"raw"})));
    assert!(session.state().overrides.is_empty());
    eprintln!("single-column edit actual helper: {new_allocs} allocations/{new_bytes} bytes");
    assert!(
        new_bytes < 128 * 1024,
        "the actual save must not clone even once the 256KiB untouched field"
    );
}
