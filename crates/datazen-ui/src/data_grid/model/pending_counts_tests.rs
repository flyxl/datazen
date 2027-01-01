//! Same actual DataGrid fixture and unchanged write batch as the prior paint
//! path. Counts are UI-only; no write or driver action is involved here.
use super::{DataGrid, PendingDisplayCounts};
use datazen_ui_api::{NativeCellCopyKind, NativeTablePage, NativeTableRowCount, TablePage};
use std::{
    borrow::Cow,
    hint::black_box,
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) fn loaded(size: u32) -> DataGrid {
    use NativeCellCopyKind::{BinaryPreview, Null, Text, Unsupported};
    let rows = (0..size)
        .map(|row| {
            vec![
                row.to_string(),
                if row % 4 < 2 {
                    String::new()
                } else {
                    format!("original-{row}-{}", "value".repeat(16))
                },
                format!("other-{row}"),
                "3 bytes".to_owned(),
            ]
        })
        .collect();
    let copy = (0..size)
        .map(|row| {
            vec![
                Text,
                if row % 4 == 0 { Null } else { Text },
                Text,
                if (row as usize) < datazen_ui_api::NATIVE_BINARY_PREVIEW_PAGE_CELLS {
                    BinaryPreview(Arc::from([0u8, 1, 2].as_slice()))
                } else {
                    Unsupported
                },
            ]
        })
        .collect();
    let mut grid = DataGrid::new();
    grid.load_native_table_page_owned(NativeTablePage {
        page: TablePage {
            table: "fixture".into(),
            columns: ["id", "note", "other", "blob"].map(str::to_owned).to_vec(),
            rows,
            page: 0,
            page_size: size,
            total_rows: size,
            sort: None,
            filter: None,
            primary_key: vec!["id".into()],
            read_only: None,
        },
        column_types: ["TEXT", "TEXT", "TEXT", "BLOB"].map(str::to_owned).to_vec(),
        primitive_identity_proven: true,
        bounded_offset: false,
        applied_plan: None,
        row_count: NativeTableRowCount::Exact(u64::from(size)),
        cell_copy_kinds: copy,
    });
    grid.set_editable(true);
    grid
}

pub(super) fn staged(size: u32) -> DataGrid {
    let mut grid = loaded(size);
    for row in 0..size {
        let value = match row % 4 {
            0 => Some("filled".into()),
            1 => Some(String::new()), // Actual unchanged empty value.
            2 => None,                // SQL NULL, not an empty string.
            _ => Some(format!("changed-{row}")),
        };
        grid.store_draft((row, 1), value, row % 2 == 0);
        if row % 3 == 0 {
            grid.store_draft((row, 2), Some("changed other".into()), false);
        }
        if row % 5 == 0 && (row as usize) < datazen_ui_api::NATIVE_BINARY_PREVIEW_PAGE_CELLS {
            grid.stage_binary_file(row, 3, Arc::from([0u8, 7, 9].as_slice()));
        }
    }
    grid.select_row(size - 1);
    let delete = grid
        .deletion_candidates()
        .expect("valid actual source row deletion");
    assert!(grid.stage_row_deletions(delete));
    grid
}

/// The exact prior display calculation: owned original copies for the dirty
/// count and complete commit DTO materialization for row counts.
fn legacy_dirty(grid: &DataGrid) -> u32 {
    let edits = grid.edits.iter().filter(|((row, col), value)| {
        !grid.deleted_rows.contains_key(row) && grid.original_edit_value(*row, *col) != value.value
    });
    let binary = grid
        .binary_edits
        .keys()
        .filter(|(row, _)| !grid.deleted_rows.contains_key(row));
    (edits.count() + binary.count() + grid.deleted_rows.len()) as u32
}

fn legacy_display(grid: &DataGrid) -> Option<PendingDisplayCounts> {
    let batch = grid.legacy_commit_batch()?;
    Some(PendingDisplayCounts {
        delete_rows: batch
            .rows
            .iter()
            .filter(|row| row.delete_originals.is_some())
            .count(),
        update_rows: batch
            .rows
            .iter()
            .filter(|row| row.delete_originals.is_none())
            .count(),
        dirty_cells: legacy_dirty(grid),
    })
}

#[test]
fn borrowed_original_uses_exact_loaded_string_and_distinguishes_empty_from_null() {
    let grid = loaded(25);
    assert_eq!(grid.original_edit_text(0, 1).as_deref(), None);
    assert_eq!(grid.original_edit_text(1, 1).as_deref(), Some(""));
    let source = grid.source.as_ref().unwrap();
    let Some(Cow::Borrowed(original)) = grid.original_edit_text(2, 1) else {
        panic!("actual loaded original must be borrowed");
    };
    assert_eq!(original.as_ptr(), source[2][1].as_ptr());
    assert_eq!(original, source[2][1]);
    assert_eq!(grid.original_edit_value(2, 1).as_deref(), Some(original));
}

#[test]
fn pending_display_matches_full_write_dto_for_real_model_25_500_5000() {
    for size in [25, 500, 5000] {
        let grid = staged(size);
        let previous = legacy_display(&grid).unwrap();
        assert_eq!(grid.pending_display_counts(), Some(previous));
        assert_eq!(grid.dirty_cells(), legacy_dirty(&grid));
        assert_eq!(previous.delete_rows, 1);
        let batch = grid.commit_batch().unwrap();
        assert!(batch.requires_typed_page);
        assert!(batch.rows.iter().any(|row| !row.binary_changes.is_empty()));
        assert!(batch.rows.iter().any(|row| row.changes.len() > 1));
        assert!(batch.rows.iter().any(|row| row
            .changes
            .iter()
            .any(|(_, original, _)| original.is_none())));
        let deleted = batch.rows.iter().find(|row| row.index == size - 1).unwrap();
        assert!(deleted.delete_originals.is_some());
        assert!(deleted.changes.is_empty() && deleted.binary_changes.is_empty());
    }
}

#[test]
fn pending_display_agrees_when_batch_is_empty_or_invalid() {
    let mut grid = loaded(3);
    assert_eq!(grid.pending_display_counts(), None);
    grid.store_draft((0, 1), None, false);
    grid.store_draft((1, 1), Some(String::new()), false);
    assert_eq!(grid.dirty_cells(), 0);
    assert_eq!(grid.pending_display_counts(), legacy_display(&grid));
    assert!(grid.commit_batch().is_none());
    // Internal malformed state must not turn a missing column into a
    // valid pending row; the unchanged batch path already refuses it.
    grid.store_draft((0, 99), Some("invalid".into()), false);
    assert!(grid.commit_batch().is_none());
    assert_eq!(grid.pending_display_counts(), None);
    assert_eq!(grid.dirty_cells(), legacy_dirty(&grid));
    let mut grid = staged(25);
    grid.source_complete = false;
    assert_eq!(grid.pending_display_counts(), legacy_display(&grid));
    assert!(grid.pending_display_counts().is_none());
    grid.source_complete = true;
    grid.table = Some(String::new());
    assert_eq!(grid.pending_display_counts(), legacy_display(&grid));
    assert!(grid.pending_display_counts().is_none());
}

pub(super) fn median(mut run: impl FnMut()) -> Duration {
    let mut samples = [Duration::ZERO; 7];
    for sample in &mut samples {
        let start = Instant::now();
        run();
        *sample = start.elapsed();
    }
    samples.sort_unstable();
    samples[3]
}

#[test]
#[ignore = "explicit isolated same-build paint-summary microbenchmark; not a functional gate"]
fn measure_pending_display_without_owned_write_batch() {
    for size in [25, 500, 5000] {
        let grid = staged(size);
        let expected = legacy_display(&grid).unwrap();
        assert_eq!(grid.pending_display_counts(), Some(expected));
        let before = median(|| {
            black_box(legacy_display(black_box(&grid)));
        });
        let after = median(|| {
            black_box(black_box(&grid).pending_display_counts());
        });
        println!("rows={size} updated={} deleted={} dirty={} before_median_us={:.3} after_median_us={:.3}",
            expected.update_rows, expected.delete_rows, expected.dirty_cells,
            before.as_secs_f64()*1e6, after.as_secs_f64()*1e6);
    }
}
