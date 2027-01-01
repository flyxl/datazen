//! Local allocation witness: previous real clone/updater fragment vs the
//! actual new single-column save. No claim about whole UI frame performance.
use super::*;
use datazen_ui::support::value_presentation::value_presentation_save::{
    apply_value_presentation_update, ValuePresentationSettingsUpdate,
};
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
    let key = key_for(column);
    // Exact previous allocation fragment: view clone, full with_column_override
    // just to check equality, then another clone into its boxed updater and
    // full reconstruction to extract precisely the one column.
    let (before, old_allocs, old_bytes) = measured(|| {
        let local = black_box(&stored).clone();
        let next = with_column_override(&local, source, column, &override_value);
        assert_ne!(next, local);
        let name = column.to_owned();
        let validated = override_value.clone();
        let update = ValuePresentationSettingsUpdate::Apply(Box::new(move |fresh| {
            with_column_override(&fresh, source, &name, &validated)
        }));
        let updated = apply_value_presentation_update(local.clone(), update);
        serde_json::to_value(
            updated
                .column_overrides
                .as_ref()
                .unwrap()
                .get(&key)
                .unwrap(),
        )
        .unwrap()
    });
    let mut session = ColumnPresentationSession::new();
    let mut payload = None;
    // Actual production save including validation, optimistic session write,
    // direct validated override serialization and success cleanup. No Host I/O
    // on either side of this local comparison.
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
    assert_eq!(payload, Some(before));
    assert!(session.state().overrides.is_empty());
    eprintln!("single-column edit: previous clone fragment {old_allocs} allocations/{old_bytes} bytes; new actual helper {new_allocs}/{new_bytes}");
    assert!(
        old_bytes > new_bytes.saturating_mul(8),
        "unchanged large settings must not be cloned"
    );
}
