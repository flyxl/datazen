mod ai_preview;
mod binary_edits;
mod cell_text;
mod column_geometry;
mod detail_selection;
mod display;
pub(super) mod find;
mod result_columns;
mod row_deletion;
mod row_selection;
#[cfg(test)]
mod pending_counts_tests;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use datazen_ui_api::{NativeCellCopyKind, NativeTablePage, NativeTableRowCount};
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

    pub fn page(&self) -> u32 {
        self.page
    }

    pub fn page_size(&self) -> u32 {
        self.page_size
    }

    /// Legacy exact-only shorthand for result grids and existing callers.
    /// Interactive table displays must read row_count(), not this shorthand.
    pub fn total_rows(&self) -> u32 {
        match self.row_count {
            NativeTableRowCount::Exact(total) => u32::try_from(total).unwrap_or(u32::MAX),
            _ => 0,
        }
    }

    pub fn row_count(&self) -> NativeTableRowCount {
        self.row_count
    }

    pub(crate) fn exact_page_count(&self) -> Option<u64> {
        let NativeTableRowCount::Exact(total) = self.row_count else {
            return None;
        };
        Some(if self.page_size == 0 {
            1
        } else {
            total.div_ceil(u64::from(self.page_size))
        })
    }

    /// Exact page count (legacy callers); not a paging bound for other kinds.
    pub fn pages(&self) -> u32 {
        u32::try_from(self.exact_page_count().unwrap_or(0)).unwrap_or(u32::MAX)
    }

    pub fn can_next_page(&self) -> bool {
        if !self.has_page() || self.page_size == 0 || self.page == u32::MAX {
            return false;
        }
        match self.exact_page_count() {
            Some(pages) => u64::from(self.page) + 1 < pages,
            None => self.bounded_offset && self.rows == self.page_size,
        }
    }

    /// The sort column the loaded page carries, as (column index, descending).
    pub fn sort(&self) -> Option<(u32, bool)> {
        self.sort
    }

    /// Why the loaded page is read-only.
    pub fn read_only_reason(&self) -> Option<&str> {
        self.read_only.as_deref()
    }

    /// The loaded page's table name, for panel titles.
    pub fn table_label(&self) -> &str {
        self.table.as_deref().unwrap_or("result")
    }

    /// True once an actual table page has been loaded. A fresh grid owns no
    /// rows while its read is pending.
    pub fn has_page(&self) -> bool {
        self.source.is_some()
    }

    pub fn focus(&self) -> (u32, u32) {
        self.focus
    }

    pub fn set_editable(&mut self, editable: bool) {
        self.editable = editable;
        if !self.is_editable() {
            self.editing = false;
            self.editor.focused = false;
        }
    }

    pub fn is_editable(&self) -> bool {
        self.editable && self.source_complete
    }

    pub fn is_editing(&self) -> bool {
        self.editing
    }

    pub(crate) fn original_row(&self, row: u32) -> usize {
        self.result_rows
            .as_ref()
            .and_then(|rows| rows.get(row as usize))
            .copied()
            .unwrap_or(row as usize)
    }

    /// No generated demo fallback: metadata actions must be attached to an actual loaded cell.
    pub(in crate::data_grid) fn has_loaded_cell(&self, row: u32, column: u32) -> bool {
        self.source
            .as_ref()
            .and_then(|rows| rows.get(row as usize))
            .and_then(|cells| cells.get(column as usize))
            .is_some()
    }

    pub(super) fn has_detail_provenance(&self) -> bool {
        self.cell_copy_kinds.iter().any(|row| !row.is_empty())
    }

    pub(super) fn detail_value(
        &self,
        row: u32,
        col: u32,
    ) -> crate::components::data_table::detail_panel::OwnedValue<'_> {
        use crate::components::data_table::detail_panel::OwnedValue;
        let value = self
            .source
            .as_ref()
            .and_then(|rows| rows.get(row as usize))
            .and_then(|cells| cells.get(col as usize));
        let kind = self
            .cell_copy_kinds
            .get(row as usize)
            .and_then(|cells| cells.get(col as usize));
        if let Some(draft) = self.edits.get(&(row, col)) {
            // The selected TEXT draft is visible as a draft, never as a
            // confirmed transport value (no Quick Look or raw copy authority).
            let confirmed_text = matches!(kind, Some(NativeCellCopyKind::Text))
                || matches!(kind, Some(NativeCellCopyKind::Null))
                    && value.is_some_and(String::is_empty);
            if self
                .table_detail_row()
                .is_some_and(|owner| owner.row == row)
                && self.is_editable()
                && self.read_only.is_none()
                && value.is_some()
                && confirmed_text
                && self
                    .column_type(col)
                    .is_some_and(|ty| ty.eq_ignore_ascii_case("TEXT"))
            {
                return match &draft.value {
                    Some(draft) if bounded_detail_text(draft) => OwnedValue::StagedText(draft),
                    None => OwnedValue::StagedNull,
                    _ => OwnedValue::Unavailable,
                };
            }
            return OwnedValue::Unavailable;
        }
        match (kind, value) {
            (Some(NativeCellCopyKind::Text), Some(value)) => OwnedValue::Text(value),
            (Some(NativeCellCopyKind::Scalar), Some(value)) => OwnedValue::Scalar(value),
            (Some(NativeCellCopyKind::BinaryPreview(bytes)), Some(_))
                if self
                    .column_type(col)
                    .is_some_and(|ty| ty.eq_ignore_ascii_case("BLOB"))
                    && bytes.len() <= datazen_ui_api::NATIVE_BINARY_PREVIEW_CELL_BYTES =>
            {
                OwnedValue::BinarySize(bytes.len())
            }
            (Some(NativeCellCopyKind::Null), Some(value)) if value.is_empty() => OwnedValue::Null,
            _ => OwnedValue::Unavailable,
        }
    }

    /// Query results' raw ordinal and original row are authoritative even
    /// when the result grid is filtered. A missing cell or missing NULL
    /// evidence for an empty string is not a fabricated value.
    pub(super) fn query_detail_value(
        &self,
        original_row: usize,
        raw: u32,
    ) -> crate::components::data_table::detail_panel::OwnedValue<'_> {
        use crate::components::data_table::detail_panel::OwnedValue;
        let Some(value) = self
            .source
            .as_ref()
            .and_then(|rows| rows.get(original_row))
            .and_then(|row| row.get(raw as usize))
        else {
            return OwnedValue::Unavailable;
        };
        match self
            .result_nulls
            .get(original_row)
            .and_then(|row| row.get(raw as usize))
        {
            Some(true) => OwnedValue::Null,
            Some(false) => OwnedValue::Scalar(value),
            None if !value.is_empty() => OwnedValue::Scalar(value),
            None => OwnedValue::Unavailable,
        }
    }

    /// Only original bytes on a claimed selected row/visible raw column;
    /// no fallback to the grid's display conversion or clipboard channel.
    pub(super) fn detail_binary(&self, row: u32, revision: u64, raw: u32) -> Option<&[u8]> {
        if self.detail_row_owner() != Some((row, revision)) {
            return None;
        }
        self.grid_binary(row, raw)
    }

    // Grid Middle has its own clicked-cell generation proof; this accessor
    // intentionally does not substitute or move the Detail selection.
    pub(super) fn grid_binary(&self, row: u32, raw: u32) -> Option<&[u8]> {
        if self.displayed_index(raw).is_none()
            || self.edits.contains_key(&(row, raw))
            || self.binary_edits.contains_key(&(row, raw))
            || !self.has_loaded_cell(row, raw)
            || !self
                .column_type(raw)
                .is_some_and(|ty| ty.eq_ignore_ascii_case("BLOB"))
        {
            return None;
        }
        let NativeCellCopyKind::BinaryPreview(bytes) =
            self.cell_copy_kinds.get(row as usize)?.get(raw as usize)?
        else {
            return None;
        };
        (bytes.len() <= datazen_ui_api::NATIVE_BINARY_PREVIEW_CELL_BYTES).then_some(bytes.as_ref())
    }

    #[cfg(test)]
    pub(super) fn temporal_paint_has_typed_page(&self) -> bool {
        self.result_rows.is_none()
            && self.rows > 0
            && self.cols > 0
            && self.cell_copy_kinds.len() == self.rows as usize
    }

    pub(super) fn temporal_paint_source_text(&self, row: u32, col: u32) -> Option<&str> {
        if self.edits.contains_key(&(row, col))
            || self.displayed_index(col).is_none()
            || !matches!(
                self.cell_copy_kinds.get(row as usize)?.get(col as usize)?,
                NativeCellCopyKind::Text
            )
        {
            return None;
        }
        self.source
            .as_ref()?
            .get(row as usize)?
            .get(col as usize)
            .map(String::as_str)
    }

    pub(in crate::data_grid) fn copy_source_cell(&self, row: u32, col: u32) -> Option<&str> {
        if self.edits.contains_key(&(row, col)) || self.binary_edits.contains_key(&(row, col)) {
            return None;
        }
        let raw = self.source.as_ref()?.get(row as usize)?.get(col as usize)?;
        match self.cell_copy_kinds.get(row as usize)?.get(col as usize)? {
            NativeCellCopyKind::Text => Some(raw.as_str()),
            // React's explicit Copy maps SQL NULL to empty clipboard text, not "NULL".
            NativeCellCopyKind::Null if raw.is_empty() => Some(""),
            _ => None,
        }
    }

    pub(super) fn primary_key_columns(&self) -> &[String] {
        &self.pk
    }

    pub fn column_name(&self, col: u32) -> Option<&str> {
        self.columns.get(col as usize).map(String::as_str)
    }

    /// Only the current native table delivery can supply declared types.
    pub(crate) fn column_type(&self, col: u32) -> Option<&str> {
        self.column_types
            .get(col as usize)
            .map(String::as_str)
            .filter(|ty| !ty.trim().is_empty())
    }

    /// The exact driver type from the selected native query receipt, without
    /// any inference from rendered text. Legacy and malformed results give None.
    pub fn query_column_type(&self, col: u32) -> Option<&str> {
        self.query_column_types
            .get(col as usize)
            .map(String::as_str)
            .filter(|name| !name.trim().is_empty())
    }

    pub(crate) fn set_query_column_types(&mut self, types: Vec<String>) {
        // Do not attach a partial header by position.
        self.query_column_types = if types.len() == self.columns.len() {
            types
        } else {
            Vec::new()
        };
    }

    pub(crate) fn is_declared_numeric(&self, col: u32) -> bool {
        self.numeric_columns
            .get(col as usize)
            .copied()
            .unwrap_or(false)
    }

    /// The column's index on the loaded page, by name.
    pub(crate) fn column_index(&self, name: &str) -> Option<u32> {
        self.columns
            .iter()
            .position(|column| column == name)
            .map(|index| index as u32)
    }

    /// The loaded page's sort, in the port's vocabulary (N6's batch echo).
    fn sort_name(&self) -> Option<datazen_ui_api::ColumnSort> {
        let (index, descending) = self.sort?;
        Some(datazen_ui_api::ColumnSort {
            column: self.column_name(index)?.to_owned(),
            descending,
        })
    }

    pub fn load_page(&mut self, page: &datazen_ui_api::TablePage) {
        self.load_page_owned(page.clone());
    }

    pub(crate) fn load_page_owned(&mut self, page: datazen_ui_api::TablePage) {
        let row_count = NativeTableRowCount::Exact(u64::from(page.total_rows));
        self.load_page_with_count_owned(page, row_count, false);
    }

    pub fn load_native_table_page(&mut self, read: &NativeTablePage) {
        self.load_native_table_page_owned(read.clone());
    }

    pub(crate) fn load_native_table_page_owned(&mut self, read: NativeTablePage) {
        let NativeTablePage {
            page,
            applied_plan,
            cell_copy_kinds,
            primitive_identity_proven,
            column_types,
            row_count,
            bounded_offset,
        } = read;
        let valid_copy_kinds = cell_copy_kinds.len() == page.rows.len()
            && cell_copy_kinds
                .iter()
                .zip(&page.rows)
                .all(|(kinds, row)| kinds.len() == row.len() && row.len() == page.columns.len());
        let copy_kinds = if valid_copy_kinds {
            cell_copy_kinds
        } else {
            Vec::new()
        };
        let column_types = (column_types.len() == page.columns.len()).then_some(column_types);
        let filter = self.load_page_with_count_owned(page, row_count, bounded_offset);
        self.applied_plan = applied_plan.map(|plan| (filter, plan));
        self.cell_copy_kinds = copy_kinds;
        self.primitive_identity_proven = primitive_identity_proven
            && valid_copy_kinds
            && column_types.is_some()
            && self.source_complete;
        if let Some(column_types) = column_types {
            use crate::support::cell_types::{resolve_cell_type, CellType};
            self.column_types = column_types;
            self.numeric_columns = self
                .column_types
                .iter()
                .map(|ty| resolve_cell_type(Some(ty), None) == CellType::Number)
                .collect();
        }
    }

    fn load_page_with_count_owned(
        &mut self,
        page: datazen_ui_api::TablePage,
        row_count: NativeTableRowCount,
        bounded_offset: bool,
    ) -> Option<datazen_ui_api::ColumnFilter> {
        if self.editing {
            self.editing = false;
            self.editor.focused = false;
        }
        self.close_focus = None;
        let datazen_ui_api::TablePage {
            table,
            columns,
            rows,
            page,
            page_size,
            total_rows: _,
            sort,
            filter,
            primary_key,
            read_only,
        } = page;
        self.rows = rows.len() as u32;
        self.cols = columns.len() as u32;
        self.source_complete = rows.iter().all(|row| row.len() == columns.len());
        self.source = Some(rows);
        self.primitive_identity_proven = false;
        self.result_rows = None;
        self.result_nulls.clear();
        self.cell_copy_kinds.clear();
        self.time_display_accepted = None;
        #[cfg(test)]
        {
            self.temporal_paint_fixture = None;
        }
        self.applied_plan = None;
        self.filter_sql_owner = None;
        self.filter_sql_menu = None;
        self.filter_sql_result = None;
        self.columns = columns;
        self.displayed = None;
        self.display_revision = self.display_revision.wrapping_add(1);
        self.column_types.clear();
        self.query_column_types.clear();
        self.numeric_columns.clear();
        self.page = page;
        self.page_size = page_size;
        self.row_count = row_count;
        self.bounded_offset = bounded_offset;
        self.pk = primary_key;
        self.sort = sort.as_ref().and_then(|sort| {
            self.columns
                .iter()
                .position(|name| name == &sort.column)
                .map(|index| (index as u32, sort.descending))
        });
        self.read_only = read_only;
        self.table = Some(table);
        // Default column geometry is implicit until actual widths are set.
        self.col_widths.clear();
        self.edits.clear();
        self.binary_edits.clear();
        self.deleted_rows.clear();
        self.anchor = (0, 0);
        self.focus = (0, 0);
        self.clear_selection();
        self.origin_col = 0;
        self.scroll_x.set(0.0);
        self.table_scroll_y.set(0.0);
        self.clear_find();
        filter
    }

    // The Detail owner depends on the logical row, not the selected column.
    // The separate HeaderLease already covers the page and column projection.
    fn detail_owner_row(&self) -> Option<u32> {
        match self.selection {
            Selection::None => None,
            Selection::Rows => self.single_selected_row(),
            Selection::Cells if self.anchor.0 == self.focus.0 => Some(self.focus.0),
            Selection::Cells => None,
        }
        .filter(|row| *row < self.rows)
    }

    fn bump_detail_selection_revision(&mut self) {
        self.detail_row_revision = self
            .detail_row_revision
            .checked_add(1)
            .expect("finite cell selection changes");
    }

    fn mark_detail_owner_change(&mut self, before: Option<u32>) {
        if before != self.detail_owner_row() {
            self.bump_detail_selection_revision();
        }
    }

    pub(super) fn detail_row_owner(&self) -> Option<(u32, u64)> {
        if !self.has_selection() {
            return None;
        }
        self.detail_owner_row()
            .map(|row| (row, self.detail_row_revision))
    }

    pub fn select(&mut self, row: u32, col: u32) {
        if self.is_projected() && self.displayed_index(col).is_none() {
            return;
        }
        self.drag_selection = None;
        if self.editing {
            self.commit_edit();
        }
        let row = row.min(self.rows.saturating_sub(1));
        let col = col.min(self.cols.saturating_sub(1));
        let before = self.detail_owner_row();
        self.clear_row_selection_state();
        self.anchor = (row, col);
        self.focus = (row, col);
        self.selection = if self.rows > 0 && self.cols > 0 {
            Selection::Cells
        } else {
            Selection::None
        };
        self.mark_detail_owner_change(before);
    }

    /// Extend an existing cell range from its original anchor. A row
    /// selection is not a cell anchor, so shift-click starts a new range.
    pub fn click_cell(&mut self, row: u32, col: u32, extend: bool) {
        if !extend
            || self.selection != Selection::Cells
            || self.editing
            || row >= self.rows
            || self.displayed_index(col).is_none()
        {
            self.select(row, col);
            return;
        }
        let before = self.detail_owner_row();
        self.focus = (row, col);
        self.mark_detail_owner_change(before);
    }

    /// Only a real drag (not a click or an inline edit) takes ownership of the
    /// cell selection. Save the previous selection so Escape can cancel it.
    pub(super) fn begin_cell_drag(&mut self, row: u32, col: u32) -> bool {
        if self.editing || row >= self.rows || self.displayed_index(col).is_none() {
            return false;
        }
        if self.drag_selection.is_none() {
            let saved = DragSelection {
                selection: self.selection,
                anchor: self.anchor,
                focus: self.focus,
                scroll: (self.scroll_x.get(), self.table_scroll_y.get()),
            };
            self.select(row, col);
            self.drag_selection = Some(saved);
        }
        true
    }

    pub(super) fn extend_cell_drag(&mut self, row: u32, col: u32) {
        if self.drag_selection.is_some() && row < self.rows && self.displayed_index(col).is_some() {
            let before = self.detail_owner_row();
            self.focus = (row, col);
            self.mark_detail_owner_change(before);
        }
    }

    pub(super) fn finish_cell_drag(&mut self, cancelled: bool) {
        if let Some(saved) = self.drag_selection.take() {
            if cancelled {
                let before = self.detail_owner_row();
                self.selection = saved.selection;
                self.anchor = saved.anchor;
                self.focus = saved.focus;
                self.mark_detail_owner_change(before);
            }
        }
    }

    /// The scroll viewport deliberately cancels rather than extending through
    /// recycled cells. The app also calls this when the grid is unmounted.
    pub(crate) fn cancel_table_drag_if_needed(&mut self, mounted: bool) -> bool {
        let displaced = self.drag_selection.as_ref().is_some_and(|drag| {
            let (x, y) = drag.scroll;
            !mounted
                || (x - self.scroll_x.get()).abs() > 0.5
                || (y - self.table_scroll_y.get()).abs() > 0.5
        });
        if displaced {
            self.finish_cell_drag(true);
        }
        displaced
    }

    /// Row identities survive a hidden projection, but it has no selected cells.
    pub fn has_selection(&self) -> bool {
        self.rows > 0
            && self.displayed_count() > 0
            && (self.selection == Selection::Cells || self.has_row_selection())
    }

    pub(super) fn all_selected(&self) -> bool {
        self.selection == Selection::Rows
            && self.rows > 0
            && self.row_selection.rows.len() == self.rows as usize
    }

    pub(super) fn toggle_select_all(&mut self) {
        self.toggle_select_all_rows();
    }

    pub fn clear_selection(&mut self) {
        self.drag_selection = None;
        let before = self.detail_owner_row();
        self.clear_row_selection_state();
        self.selection = Selection::None;
        self.anchor = self.focus;
        self.mark_detail_owner_change(before);
    }

    pub fn begin_edit(&mut self) {
        if !self.is_editable()
            || self.rows == 0
            || self.displayed_index(self.focus.1).is_none()
            || self.is_row_selection()
            || self.binary_edits.contains_key(&self.focus)
        {
            return;
        }
        if self.editing {
            self.commit_edit();
        }
        let before = self.detail_owner_row();
        self.clear_row_selection_state();
        self.selection = Selection::Cells;
        self.mark_detail_owner_change(before);
        self.editor = TextEdit::new(self.cell(self.focus.0, self.focus.1));
        self.editor.focused = true;
        self.editing = true;
    }

    /// Cancel the transient cell editor without changing its staged or source value.
    pub fn cancel_edit(&mut self) {
        self.editing = false;
        self.editor.focused = false;
    }

    pub fn commit_edit(&mut self) {
        if !self.editing {
            return;
        }
        // The typed editor only stages values through its validated key handler.
        // Selection changes also call this method and must not stage raw dates.
        if super::temporal_edit::kind(self, self.focus).is_some() {
            self.cancel_edit();
            return;
        }
        self.stage_local_text(self.focus, self.editor.text.clone());
        self.editing = false;
        // The editor element is about to unmount; an editor that keeps the IME
        // focus eats Command keys that belong to the grid (copy, select-all).
        self.editor.focused = false;
    }

    fn stage_local_text(&mut self, cell: (u32, u32), value: String) {
        self.stage_local_value(cell, Some(value));
    }

    fn stage_local_value(&mut self, cell: (u32, u32), value: Option<String>) {
        if self.source_complete && !self.binary_edits.contains_key(&cell) {
            self.store_draft(cell, value, false);
        }
    }

    fn store_draft(&mut self, cell: (u32, u32), value: Option<String>, requires_typed_page: bool) {
        let requires_typed_page = requires_typed_page
            || self
                .edits
                .get(&cell)
                .is_some_and(|draft| draft.requires_typed_page);
        self.edits.insert(cell, CellDraft { value, requires_typed_page });
    }

    pub(crate) fn has_typed_page_edits(&self) -> bool {
        self.edits.values().any(|draft| draft.requires_typed_page)
    }

    pub(super) fn commit_temporal_edit(&mut self, text: &str) {
        if self.editing && self.is_editable() {
            self.stage_temporal_edit(self.focus, text);
            self.cancel_edit();
        }
    }

    pub(super) fn stage_temporal_edit(&mut self, cell: (u32, u32), text: &str) {
        if self.source_complete {
            self.store_draft(cell, (!text.is_empty()).then(|| text.to_owned()), false);
        }
    }

    fn original_edit_text(&self, row: u32, col: u32) -> Option<Cow<'_, str>> {
        let row = self.original_row(row);
        let kind = self
            .cell_copy_kinds
            .get(row)
            .and_then(|cells| cells.get(col as usize));
        if matches!(kind, Some(NativeCellCopyKind::Null)) {
            None
        } else {
            Some(self.source_text(row, col))
        }
    }

    fn original_edit_value(&self, row: u32, col: u32) -> Option<String> {
        self.original_edit_text(row, col).map(Cow::into_owned)
    }

    pub(super) fn is_table_null(&self, row: u32, col: u32) -> bool {
        if self.binary_edits.contains_key(&(row, col)) {
            return false;
        }
        match self.edits.get(&(row, col)) {
            Some(draft) => draft.value.is_none(),
            None => matches!(
                self.cell_copy_kinds
                    .get(self.original_row(row))
                    .and_then(|cells| cells.get(col as usize)),
                Some(NativeCellCopyKind::Null)
            ),
        }
    }

    pub(crate) fn has_nullable_edits(&self) -> bool {
        self.edits.iter().any(|(&(row, col), value)| {
            value.value.is_none() || self.original_edit_text(row, col).is_none()
        })
    }

    /// Existing local draft path only. The modal independently proves the
    /// live Table lease and ticket before calling this focused staging seam.
    pub(super) fn can_stage_owned_text(
        &self,
        row: u32,
        origin: QuickLookWrite,
        raw: u32,
        expected_column: &str,
        expected_source: &str,
        replacement: &str,
    ) -> bool {
        const MAX_BYTES: usize = 16 * 1024;
        let bounded_text = |value: &str| {
            value.len() <= MAX_BYTES
                && !value.contains('\0')
                && (!matches!(value.trim_start().as_bytes().first(), Some(b'{' | b'['))
                    || super::quick_look_structured::admits_structure(value))
        };
        let live_origin = match origin {
            QuickLookWrite::Selected(revision) => self.detail_row_owner() == Some((row, revision)),
            QuickLookWrite::Clicked => self.has_loaded_cell(row, raw),
        };
        live_origin
            && self.is_editable()
            && self.read_only.is_none()
            && !self.editing
            && self.displayed_index(raw).is_some()
            && !self.pk.is_empty()
            && self.column_name(raw) == Some(expected_column)
            && !self.is_primary_key(expected_column)
            && self
                .column_type(raw)
                .is_some_and(|ty| ty.eq_ignore_ascii_case("TEXT"))
            && bounded_text(expected_source)
            && bounded_text(replacement)
            && matches!(self.detail_value(row, raw),
                crate::components::data_table::detail_panel::OwnedValue::Text(text) if text == expected_source)
    }

    pub(super) fn stage_owned_quick_look_text(
        &mut self,
        row: u32,
        origin: QuickLookWrite,
        raw: u32,
        expected_column: &str,
        expected_source: &str,
        replacement: String,
    ) -> bool {
        if !self.can_stage_owned_text(
            row,
            origin,
            raw,
            expected_column,
            expected_source,
            &replacement,
        ) {
            return false;
        }
        if replacement != expected_source {
            self.stage_local_text((row, raw), replacement);
        }
        true
    }

    pub(crate) fn set_result_nulls(&mut self, nulls: Vec<Vec<bool>>) {
        self.result_nulls = nulls;
    }

    pub(crate) fn is_result_null(&self, row: usize, column: u32) -> bool {
        self.result_nulls
            .get(row)
            .and_then(|cells| cells.get(column as usize))
            .copied()
            .unwrap_or(false)
    }

    pub(crate) fn patch_result_cell(&mut self, row: usize, col: u32, value: String, is_null: bool) {
        if let Some(cell) = self
            .source
            .as_mut()
            .and_then(|rows| rows.get_mut(row))
            .and_then(|cells| cells.get_mut(col as usize))
        {
            *cell = value;
        }
        if let Some(cell) = self
            .result_nulls
            .get_mut(row)
            .and_then(|cells| cells.get_mut(col as usize))
        {
            *cell = is_null;
        }
    }

    pub(super) fn has_unfinished_interaction(&self) -> bool {
        self.editing
            || !self.edits.is_empty()
            || !self.binary_edits.is_empty()
            || !self.deleted_rows.is_empty()
            || self.drag_selection.is_some()
    }

    /// Count changed cells and staged row deletions. A deleted row replaces
    /// its cell drafts in this count until its deletion is undone.
    pub fn dirty_cells(&self) -> u32 {
        let edits = self.edits.iter().filter(|((row, col), value)| {
            !self.deleted_rows.contains_key(row)
                && self.original_edit_text(*row, *col).as_deref() != value.value.as_deref()
        });
        let binary = self
            .binary_edits
            .keys()
            .filter(|(row, _)| !self.deleted_rows.contains_key(row));
        (edits.count() + binary.count() + self.deleted_rows.len()) as u32
    }

    /// Count the same effective rows as commit_batch without creating write
    /// DTOs, original/PK Strings or binary replacements on each paint.
    /// Invalid/missing columns suppress the summary just as the batch does.
    pub(crate) fn pending_display_counts(&self) -> Option<PendingDisplayCounts> {
        if self.table_label().is_empty() || !self.source_complete {
            return None;
        }
        let mut updated = HashSet::new();
        let mut dirty = self.deleted_rows.len();
        for (&(row, col), value) in &self.edits {
            if self.deleted_rows.contains_key(&row) {
                continue;
            }
            self.column_name(col)?;
            if self.original_edit_text(row, col).as_deref() != value.value.as_deref() {
                updated.insert(row);
                dirty += 1;
            }
        }
        for &(row, _) in self.binary_edits.keys() {
            if !self.deleted_rows.contains_key(&row) {
                updated.insert(row);
                dirty += 1;
            }
        }
        // stage_row_deletions verifies the actual RowEdit, keyed by its index;
        // a staged deletion therefore suppresses that same row's cell drafts.
        let delete_rows = self
            .deleted_rows
            .values()
            .filter(|row| row.delete_originals.is_some())
            .count();
        let update_rows = updated.len() + self.deleted_rows.len() - delete_rows;
        (update_rows + delete_rows > 0).then_some(PendingDisplayCounts {
            update_rows,
            delete_rows,
            dirty_cells: dirty as u32,
        })
    }

    /// The staged edits as one batch for the commit use case: (row, column
    /// name, value), rows numbered as the loaded page numbers them.
    pub fn staged_edits(&self) -> Vec<(u32, String, String)> {
        if !self.source_complete {
            return Vec::new();
        }
        let mut edits: Vec<(u32, String, String)> = self
            .edits
            .iter()
            .filter_map(|((row, col), value)| {
                self.column_name(*col)
                    .zip(value.value.as_ref())
                    .map(|(column, value)| (*row, column.to_owned(), value.clone()))
            })
            .collect();
        edits.sort_by_key(|(row, _, _)| *row);
        edits
    }

    /// The staged edits as one commit batch (N6): each edited row addressed
    /// by the primary-key values the page showed, each change carrying the
    /// original the page loaded, to preserve the exact reviewed snapshot.
    /// A live non-key compare-and-swap is a separate Core write contract.
    pub fn commit_batch(&self) -> Option<datazen_ui_api::CellEditBatch> {
        let table = self.table_label().to_owned();
        if table.is_empty() || !self.source_complete {
            return None;
        }
        let mut staged: Vec<_> = self.edits.iter().collect();
        staged.sort_by_key(|(&cell, _)| cell);
        let mut rows: Vec<_> = self.deleted_rows.values().cloned().collect();
        let mut requires_typed_page = false;
        for (&(row, col), value) in staged {
            if self.deleted_rows.contains_key(&row) {
                continue;
            }
            let column = self.column_name(col)?.to_owned();
            let original = self.original_edit_value(row, col);
            if original == value.value {
                continue;
            }
            let entry = self.row_edit_entry(&mut rows, row);
            requires_typed_page |= value.requires_typed_page;
            entry.changes.push((column, original, value.value.clone()));
        }
        for (&(row, _), edit) in &self.binary_edits {
            if !self.deleted_rows.contains_key(&row) {
                self.row_edit_entry(&mut rows, row)
                    .binary_changes
                    .push(edit.clone());
            }
        }
        if rows.is_empty() {
            return None;
        }
        rows.sort_by_key(|row| row.index);
        Some(datazen_ui_api::CellEditBatch {
            table,
            page: self.page,
            page_size: self.page_size,
            sort: self.sort_name(),
            filter: None,
            rows,
            requires_typed_page,
        })
    }

    fn row_edit_entry<'a>(
        &self,
        rows: &'a mut Vec<datazen_ui_api::RowEdit>,
        row: u32,
    ) -> &'a mut datazen_ui_api::RowEdit {
        let at = match rows.iter().position(|edit| edit.index == row) {
            Some(at) => at,
            None => {
                let identity = self
                    .pk
                    .iter()
                    .map(|name| {
                        let value = self
                            .column_index(name)
                            .map(|index| self.original(row, index))
                            .unwrap_or_default();
                        (name.clone(), value)
                    })
                    .collect();
                rows.push(datazen_ui_api::RowEdit {
                    index: row,
                    identity,
                    changes: Vec::new(),
                    delete_originals: None,
                    binary_changes: Vec::new(),
                });
                rows.len() - 1
            }
        };
        &mut rows[at]
    }

    /// Paste TSV with the focus cell as the top-left. Cells outside the grid are dropped.
    pub fn paste_tsv(&mut self, text: &str) {
        if !self.source_complete || self.is_row_selection() {
            return;
        }
        if self.editing {
            self.commit_edit();
        }
        let (row0, col0) = self.focus;
        let Some(start) = self.displayed_index(col0) else {
            return;
        };
        for (dr, line) in text.split('\n').enumerate() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            for (dc, value) in line.split('\t').enumerate() {
                let Some(row) = (row0 as usize).checked_add(dr) else {
                    continue;
                };
                let Some(col) = (start as usize)
                    .checked_add(dc)
                    .and_then(|index| u32::try_from(index).ok())
                    .and_then(|at| self.displayed_raw(at))
                else {
                    continue;
                };
                if row < self.rows as usize {
                    self.stage_local_text((row as u32, col), value.to_owned());
                }
            }
        }
    }

    pub fn nudge(&mut self, dr: i32, dc: i32, extend: bool) {
        let count = self.displayed_count();
        if self.editing || self.rows == 0 || count == 0 {
            return;
        }
        let row = self.selected_row().unwrap_or(self.focus.0);
        let r = (row as i32 + dr).clamp(0, self.rows as i32 - 1) as u32;
        let position = self.displayed_index(self.focus.1).unwrap_or(0);
        let next = (position as i32 + dc).clamp(0, count as i32 - 1) as u32;
        let Some(c) = self.displayed_raw(next) else {
            return;
        };
        let before = self.detail_owner_row();
        self.focus = (r, c);
        if !extend || self.selection != Selection::Cells {
            self.anchor = (r, c);
        }
        self.clear_row_selection_state();
        self.selection = Selection::Cells;
        self.mark_detail_owner_change(before);
        if !self.is_projected() {
            self.reveal_focus();
        }
    }

    pub fn rect(&self) -> (u32, u32, u32, u32) {
        if let Some(row) = self.selected_row() {
            return (row, row, 0, self.cols.saturating_sub(1));
        }
        if self.is_row_selection() {
            let first = self.row_selection.rows.first().copied().unwrap_or(0);
            let last = self.row_selection.rows.last().copied().unwrap_or(first);
            return (first, last, 0, self.cols.saturating_sub(1));
        }
        let r0 = self.anchor.0.min(self.focus.0);
        let r1 = self.anchor.0.max(self.focus.0);
        let c0 = self.anchor.1.min(self.focus.1);
        let c1 = self.anchor.1.max(self.focus.1);
        (r0, r1, c0, c1)
    }

    pub fn covers(&self, row: u32, col: u32) -> bool {
        if !self.has_selection() || self.displayed_index(col).is_none() {
            return false;
        }
        if self.is_row_selection() {
            return self.row_selection.rows.contains(&row);
        }
        let (r0, r1, c0, c1) = self.rect();
        row >= r0 && row <= r1 && col >= c0 && col <= c1
    }
}
