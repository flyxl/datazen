//! Local allocation witness for the actual quick-filter parse/apply pipeline.
//! The counter measures allocations requested by this test thread only.
use super::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

thread_local! {
    static MEASURE: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

struct Counter;

fn record(bytes: usize) {
    if MEASURE.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCS.try_with(|n| n.set(n.get().saturating_add(1)));
        let _ = BYTES.try_with(|n| n.set(n.get().saturating_add(bytes)));
    }
}

unsafe impl GlobalAlloc for Counter {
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
static ALLOCATOR: Counter = Counter;

fn measured<T>(run: impl FnOnce() -> T) -> (T, usize, usize) {
    ALLOCS.with(|n| n.set(0));
    BYTES.with(|n| n.set(0));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            MEASURE.with(|n| n.set(false));
        }
    }
    MEASURE.with(|n| n.set(true));
    let reset = Reset;
    let result = run();
    drop(reset);
    (result, ALLOCS.with(Cell::get), BYTES.with(Cell::get))
}

#[test]
fn quick_filter_actual_pipeline_allocation_witness() {
    let mut expression = String::new();
    let mut columns = Vec::new();
    let mut expected = Vec::new();
    for index in 0..128 {
        let column = format!("field_{index:03}");
        let value = format!("fixture-{index:03}-{}", "x".repeat(64));
        let connector = if index == 0 {
            None
        } else if index % 4 == 0 {
            expression.push_str(" OR ");
            Some(FilterExpressionLogic::Or)
        } else {
            expression.push_str(" AND ");
            Some(FilterExpressionLogic::And)
        };
        expression.push_str(&format!("{column} = '{value}'"));
        columns.push(column.clone());
        expected.push(FilterCondition {
            column,
            operator: FilterOperator::Eq,
            value: Some(serde_json::Value::String(value)),
            connector,
        });
    }
    let (actual, allocs, bytes) =
        measured(|| parse_filter_for_apply(black_box(&expression), black_box(&columns)).unwrap());
    assert_eq!(actual, expected);
    eprintln!("quick filter actual parse/apply: {allocs} allocations/{bytes} bytes");
}
