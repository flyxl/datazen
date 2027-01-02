mod ai_preview;
mod binary_edits;
mod cell_edits;
mod cell_selection;
mod cell_text;
mod column_geometry;
#[cfg(test)]
mod commit_batch_tests;
mod detail_selection;
mod display;
pub(super) mod find;
mod page;
#[cfg(test)]
mod pending_counts_tests;
mod pending_edits;
mod result_columns;
mod row_deletion;
mod row_selection;
mod source_cells;

use std::collections::{BTreeMap, HashMap};

use datazen_ui_api::{NativeCellCopyKind, NativeTableRowCount};
use rune::TextEdit;

pub const ROW_H: f32 = 28.0;
pub const COL_W: f32 = 120.0;
const MIN_COL_W: u32 = 40;
/// Default width of the row-number gutter (A4).
pub const GUTTER_W: f32 = 40.0;
/// Retained dimensions of the explicit synthetic model-test workload.
pub const ROW_COUNT: u32 = 20_000;
pub const COL_COUNT: u32 = 200;
/// Minimum window built for one mounted row, besides the pinned prefix.
pub const COL_WINDOW: u32 = 12;

#[derive(Clone, Copy)]
pub(super) enum QuickLookWrite {
    Selected(u64),
    Clicked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selection {
    None,
    Cells,
    Rows,
}

struct DragSelection {
    selection: Selection,
    anchor: (u32, u32),
    focus: (u32, u32),
    scroll: (f32, f32),
}

pub(super) fn bounded_detail_text(value: &str) -> bool {
    value.len() <= 16 * 1024 && !value.contains('\0')
}

struct CellDraft {
    value: Option<String>,
    requires_typed_page: bool,
}

/// Display-only summary of the same staged rows a batch would contain.
/// Never a writable receipt or an authorization for commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PendingDisplayCounts {
    pub(crate) update_rows: usize,
    pub(crate) delete_rows: usize,
    pub(crate) dirty_cells: u32,
}

pub struct DataGrid {
    pub(super) close_focus: Option<super::close_tab::Lease>,
    pub(crate) view_read_only_tip_until: Option<f64>,
    pub rows: u32,
    pub cols: u32,
    deleted_rows: BTreeMap<u32, datazen_ui_api::RowEdit>,
    edits: HashMap<(u32, u32), CellDraft>,
    binary_edits: std::collections::BTreeMap<(u32, u32), datazen_ui_api::BinaryCellEdit>,
    source: Option<Vec<Vec<String>>>,
    /// All cells in the loaded snapshot have an actual source value. A
    /// malformed row must never turn a missing cell/PK into a writable value.
    source_complete: bool,
    primitive_identity_proven: bool,
    result_rows: Option<Vec<usize>>,
    result_nulls: Vec<Vec<bool>>,
    cell_copy_kinds: Vec<Vec<NativeCellCopyKind>>,
    pub(crate) time_display_accepted: Option<super::temporal_paint::AcceptedPaint>,
    // The private renderer harness has no production receipt or preference producer.
    #[cfg(test)]
    pub(super) temporal_paint_fixture: Option<super::temporal_paint::Fixture>,
    pub(super) applied_plan: Option<(
        Option<datazen_ui_api::ColumnFilter>,
        datazen_ui_api::NativeAppliedTablePlan,
    )>,
    pub(super) filter_first: super::filter_sql::Draft,
    pub(super) filter_editor_host: crate::components::filter_editor::FilterEditorState,
    pub(super) filter_mode: crate::components::filter_editor::FilterPanelMode,
    pub(super) filter_first_present: bool,
    pub(super) filter_editing: Option<usize>,
    pub(super) filter_picker: Option<super::filter_sql::Picker>,

    pub(super) filter_draft_logic: datazen_ui_api::FilterConnector,
    pub(super) filter_extra: Vec<super::filter_sql::Draft>,

    pub(super) filter_draft_owner: Option<(u32, u32)>,
    pub(super) filter_panel_owner: Option<(u32, u32)>,
    pub(super) quick_filter_error: Option<super::quick_filter::Error>,
    pub(super) quick_filter_pending_blur: Option<(u32, u32)>,
    pub(super) toolbar: super::table_toolbar::Toolbar,
    pub(super) filter_sql_owner: Option<(u32, u32, u32)>,
    pub(super) filter_sql_menu: Option<(super::freeze::HeaderLease, u64)>,
    pub(super) filter_sql_preview_opener: super::filter_sql::PreviewOpener,
    pub(super) filter_sql_result: Option<Result<datazen_ui_api::NativeAppliedTablePlan, String>>,
    pub(super) filter_sql_copied_until: Option<f64>,
    columns: Vec<String>,
    column_types: Vec<String>,
    query_column_types: Vec<String>,
    numeric_columns: Vec<bool>,
    displayed: Option<Vec<u32>>,
    display_revision: u64,
    /// Per-column widths in points (A4), persisted per table.
    col_widths: Vec<u32>,
    pub anchor: (u32, u32),
    pub focus: (u32, u32),
    selection: Selection,
    row_selection: datazen_ui_api::RowSelection,
    detail_row_revision: u64,
    drag_selection: Option<DragSelection>,
    pub editing: bool,
    editable: bool,
    page: u32,
    page_size: u32,
    row_count: NativeTableRowCount,
    bounded_offset: bool,
    /// The sort the loaded page was opened with, as a column index.
    sort: Option<(u32, bool)>,
    /// The loaded page's primary-key column names (N6): the commit batch
    /// addresses rows by them.
    pk: Vec<String>,
    /// Why the loaded page is read-only; None means writable.
    read_only: Option<String>,
    /// The loaded page's table name, for panel titles.
    table: Option<String>,
    pub editor: TextEdit,
    /// Horizontal scroll, in points. `on_scroll_offset` writes it; it cannot touch this struct.
    scroll_x: rune::Live<f32>,
    // Only the table sheet observes Y: a virtualized source row can disappear
    // before Rune can send its captured cell a final pointer event.
    table_scroll_y: rune::Live<f32>,
    table_viewport_width: rune::Live<f32>,
    origin_col: u32,
    /// Result/find state (A5): the active needle, every matching cell in
    /// row-major order, and the current hit's index in that list.
    find_needle: String,
    find_hits: Vec<(u32, u32)>,
    find_index: Option<usize>,
}

impl std::fmt::Debug for DataGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataGrid")
            .field("rows", &self.rows)
            .field("cols", &self.cols)
            .field("page", &self.page)
            .field("page_size", &self.page_size)
            .field("row_count", &self.row_count)
            .field("table", &self.table)
            .field("read_only", &self.read_only)
            .field("origin_col", &self.origin_col)
            .finish_non_exhaustive()
    }
}

impl Default for DataGrid {
    fn default() -> Self {
        Self::new()
    }
}

impl DataGrid {
    pub fn new() -> Self {
        Self {
            rows: 0,
            cols: 0,
            edits: HashMap::new(),
            binary_edits: BTreeMap::new(),
            deleted_rows: BTreeMap::new(),
            source: None,
            source_complete: false,
            primitive_identity_proven: false,
            result_rows: None,
            result_nulls: Vec::new(),
            cell_copy_kinds: Vec::new(),
            time_display_accepted: None,
            #[cfg(test)]
            temporal_paint_fixture: None,
            close_focus: None,
            applied_plan: None,
            filter_first: Default::default(),
            filter_editor_host: Default::default(),
            filter_mode: crate::components::filter_editor::FilterPanelMode::Structured,
            filter_first_present: true,
            filter_editing: Some(0),
            filter_picker: None,

            filter_extra: Vec::new(),
            filter_draft_logic: datazen_ui_api::FilterConnector::And,

            filter_draft_owner: None,
            filter_panel_owner: None,
            quick_filter_error: None,
            quick_filter_pending_blur: None,
            toolbar: Default::default(),
            view_read_only_tip_until: None,
            filter_sql_owner: None,
            filter_sql_menu: None,
            filter_sql_preview_opener: super::filter_sql::PreviewOpener::Structured,
            filter_sql_result: None,
            filter_sql_copied_until: None,
            columns: Vec::new(),
            column_types: Vec::new(),
            query_column_types: Vec::new(),
            numeric_columns: Vec::new(),
            displayed: None,
            display_revision: 0,
            col_widths: Vec::new(),
            anchor: (0, 0),
            focus: (0, 0),
            selection: Selection::None,
            row_selection: Default::default(),
            detail_row_revision: 0,
            drag_selection: None,
            editing: false,
            editable: true,
            page: 0,
            page_size: 0,
            row_count: NativeTableRowCount::Exact(0),
            bounded_offset: false,
            sort: None,
            pk: Vec::new(),
            read_only: None,
            table: None,
            editor: TextEdit::new(String::new()),
            scroll_x: rune::Live::new(0.0),
            table_scroll_y: rune::Live::new(0.0),
            table_viewport_width: rune::Live::new(0.0),
            origin_col: 0,
            find_needle: String::new(),
            find_hits: Vec::new(),
            find_index: None,
        }
    }

    /// Virtual grid workload for layout/edit model tests only. Product grids
    /// start empty and obtain every row from an actual loaded TablePage.
    #[cfg(test)]
    pub(crate) fn synthetic_fixture() -> Self {
        Self {
            rows: ROW_COUNT,
            cols: COL_COUNT,
            columns: (0..COL_COUNT).map(|column| format!("c{column}")).collect(),
            source_complete: true,
            selection: Selection::Cells,
            ..Self::new()
        }
    }
}
