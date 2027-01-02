use super::*;
use datazen_ui_api::{
    types::{DefaultTableSort, GridDensity, RowCountMode, TableDataPreferences},
    ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
};
use std::{cell::Cell, rc::Rc};

type Counts = Rc<Cell<[u32; 8]>>;

struct CountingAdapter {
    counts: Counts,
    batch: Option<Result<TableDataPreferences, String>>,
    partial: bool,
}

datazen_ui_api::default_desktop_ports!(CountingAdapter, except PreferencesPort);

impl CountingAdapter {
    fn record(&self, index: usize) {
        let mut counts = self.counts.get();
        counts[index] += 1;
        self.counts.set(counts);
    }
}

impl datazen_ui_api::ports::ConnectionPort for CountingAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(vec![])
    }
}
impl datazen_ui_api::ports::TablePort for CountingAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("painting preferences must never read table data")
    }
    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("painting preferences must never write data")
    }
}
impl datazen_ui_api::ports::PreferencesPort for CountingAdapter {
    fn read_native_table_data_preferences(&self) -> Option<Result<TableDataPreferences, String>> {
        self.record(0);
        self.batch.clone()
    }
    fn read_native_row_count_mode(&self) -> Result<RowCountMode, String> {
        self.record(1);
        Ok(RowCountMode::Exact)
    }
    fn read_native_default_table_sort(&self) -> Result<DefaultTableSort, String> {
        self.record(2);
        Ok(DefaultTableSort::None)
    }
    fn read_native_grid_density(&self) -> Result<GridDensity, String> {
        self.record(3);
        Ok(GridDensity::Compact)
    }
    fn read_native_row_count_estimate_threshold(&self) -> Result<u64, String> {
        self.record(4);
        Ok(42)
    }
    fn read_native_grid_alternating_rows(&self) -> Result<bool, String> {
        self.record(5);
        if self.partial {
            Err("not supported".into())
        } else {
            Ok(false)
        }
    }
    fn read_native_grid_row_numbers(&self) -> Result<bool, String> {
        self.record(6);
        Ok(false)
    }
    fn read_native_grid_auto_hide_scrollbar(&self) -> Result<bool, String> {
        self.record(7);
        Ok(true)
    }
}
impl DesktopAdapter for CountingAdapter {}

fn fixture(
    batch: Option<Result<TableDataPreferences, String>>,
    partial: bool,
) -> (crate::AppState, Counts) {
    let counts = Rc::new(Cell::new([0; 8]));
    let mut state = crate::AppState::default();
    state.desktop = Box::new(CountingAdapter {
        counts: Rc::clone(&counts),
        batch,
        partial,
    });
    (state, counts)
}

#[test]
fn one_authoritative_projection_per_paint_or_settings_refresh() {
    let snapshot = TableDataPreferences {
        row_count_mode: RowCountMode::Estimated,
        default_table_sort: DefaultTableSort::PrimaryKeyDesc,
        grid_density: GridDensity::Relaxed,
        row_count_estimate_threshold: 99,
        grid_alternating_rows: false,
        grid_row_numbers: false,
        grid_auto_hide_scrollbar: true,
    };
    let (mut state, counts) = fixture(Some(Ok(snapshot)), false);
    for (slot, base) in [(GridSlot::Table, ROW_H as i64), (GridSlot::Result, 32)] {
        let paint = CellPaint::for_slot(&state, slot, false);
        assert_eq!(
            paint.row_height,
            row_height_for_density(base, snapshot.grid_density) as f32
        );
        assert!(!paint.alternating_rows);
        assert!(!paint.show_row_numbers);
        assert!(paint.auto_hide_scrollbars);
        assert_eq!(paint.gutter_width(), 0.0);
    }
    assert_eq!(counts.get(), [2, 0, 0, 0, 0, 0, 0, 0]);

    crate::views::settings::native_data_browsing_settings::refresh(&mut state);
    let visible = &state
        .settings.settings_content
        .native_table_data_settings
        .as_ref()
        .unwrap()
        .settings;
    assert_eq!(*visible, snapshot);
    assert_eq!(counts.get(), [3, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn older_adapters_keep_individual_capabilities_and_errors_are_not_successful_settings() {
    let (mut state, counts) = fixture(None, false);
    crate::views::settings::native_data_browsing_settings::refresh(&mut state);
    assert_eq!(counts.get(), [1; 8]);
    assert_eq!(
        state
            .settings.settings_content
            .native_table_data_settings
            .as_ref()
            .unwrap()
            .settings,
        TableDataPreferences {
            row_count_mode: RowCountMode::Exact,
            default_table_sort: DefaultTableSort::None,
            grid_density: GridDensity::Compact,
            row_count_estimate_threshold: 42,
            grid_alternating_rows: false,
            grid_row_numbers: false,
            grid_auto_hide_scrollbar: true,
        }
    );

    for batch in [None, Some(Err("settings read refused".into()))] {
        let (mut state, counts) = fixture(batch.clone(), true);
        crate::views::settings::native_data_browsing_settings::refresh(&mut state);
        assert!(state.settings.settings_content.native_table_data_settings.is_none());
        assert_eq!(
            counts.get(),
            if batch.is_none() {
                [1, 1, 1, 1, 1, 1, 0, 0]
            } else {
                [1, 0, 0, 0, 0, 0, 0, 0]
            }
        );
        counts.set([0; 8]);
        let paint = CellPaint::for_slot(&state, GridSlot::Table, false);
        assert_eq!(
            paint.row_height,
            row_height_for_density(ROW_H as i64, GridDensity::Compact) as f32
        );
        assert!(
            paint.alternating_rows,
            "unsupported toggle retains its original default"
        );
        assert!(
            !paint.show_row_numbers,
            "other supported scalar values remain effective"
        );
        assert!(paint.auto_hide_scrollbars);
        assert_eq!(counts.get(), [1, 0, 0, 1, 0, 1, 1, 1]);
    }
}
