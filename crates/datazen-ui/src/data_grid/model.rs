mod binary_edits;
mod display;
mod result_columns;
mod row_deletion;
mod row_selection;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use datazen_ui_api::{NativeCellCopyKind, NativeTablePage, NativeTableRowCount};
use rune::TextEdit;

pub const ROW_H: f32 = 28.0;
pub const COL_W: f32 = 120.0;
const MIN_COL_W: u32 = 40;
/// Default width of the row-number gutter (A4).
pub const GUTTER_W: f32 = 40.0;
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

pub struct DataGrid {
    pub(super) close_focus: Option<super::close_tab::Lease>,
    pub(crate) view_read_only_tip_until: Option<f64>,
    pub rows: u32,
    pub cols: u32,
    deleted_rows: BTreeMap<u32, datazen_ui_api::RowEdit>,
    edits: HashMap<(u32, u32), Option<String>>,
    binary_edits: std::collections::BTreeMap<(u32, u32), datazen_ui_api::BinaryCellEdit>,
    source: Option<Vec<Vec<String>>>,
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
    pub(super) filter_panel_column: u32,
    pub(super) filter_editor_host: crate::components::filter_editor::FilterEditorState,
    pub(super) filter_mode: crate::components::filter_editor::FilterPanelMode,
    pub(super) filter_first_present: bool,
    pub(super) filter_editing: Option<usize>,
    pub(super) filter_picker: Option<super::filter_sql::Picker>,
    pub(super) filter_panel_operator: usize,
    pub(super) filter_draft_logic: datazen_ui_api::FilterConnector,
    pub(super) filter_extra: Vec<super::filter_sql::Draft>,
    pub(super) filter_panel_value: TextEdit,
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
    selected_rows: BTreeSet<u32>,
    last_selected_row: Option<u32>,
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
            rows: ROW_COUNT,
            cols: COL_COUNT,
            edits: HashMap::new(),
            binary_edits: BTreeMap::new(),
            deleted_rows: BTreeMap::new(),
            source: None,
            result_rows: None,
            result_nulls: Vec::new(),
            cell_copy_kinds: Vec::new(),
            time_display_accepted: None,
            #[cfg(test)]
            temporal_paint_fixture: None,
            close_focus: None,
            applied_plan: None,
            filter_panel_column: 0,
            filter_editor_host: Default::default(),
            filter_mode: crate::components::filter_editor::FilterPanelMode::Structured,
            filter_first_present: true,
            filter_editing: Some(0),
            filter_picker: None,
            filter_panel_operator: 0,
            filter_extra: Vec::new(),
            filter_draft_logic: datazen_ui_api::FilterConnector::And,
            filter_panel_value: TextEdit::new(String::new()),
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
            selection: Selection::Cells,
            selected_rows: BTreeSet::new(),
            last_selected_row: None,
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

    pub fn origin_col(&self) -> u32 {
        self.origin_col
    }

    /// True once a table page has been loaded. The fresh grid is only the POC
    /// demo surface and is not a product page.
    pub fn has_page(&self) -> bool {
        self.source.is_some()
    }

    pub fn focus(&self) -> (u32, u32) {
        self.focus
    }

    pub fn set_editable(&mut self, editable: bool) {
        self.editable = editable;
        if !editable {
            self.editing = false;
            self.editor.focused = false;
        }
    }

    pub fn is_editable(&self) -> bool {
        self.editable
    }

    pub fn is_editing(&self) -> bool {
        self.editing
    }

    pub fn scroll_x(&self) -> rune::Live<f32> {
        self.scroll_x.clone()
    }

    pub(super) fn table_scroll_y(&self) -> rune::Live<f32> {
        self.table_scroll_y.clone()
    }

    /// A4: width of one data column in points (persisted per table).
    pub fn col_w(&self, col: u32) -> f32 {
        self.col_widths
            .get(col as usize)
            .copied()
            .unwrap_or(COL_W as u32) as f32
    }

    /// A4: set one column width in points.
    pub fn set_col_w(&mut self, col: u32, width: u32) {
        let width = width.max(MIN_COL_W);
        if self.col_widths.len() < self.cols as usize {
            self.col_widths.resize(self.cols as usize, COL_W as u32);
        }
        if let Some(slot) = self.col_widths.get_mut(col as usize) {
            *slot = width;
        }
    }

    /// A4: all column widths in order (length = cols).
    pub fn column_widths(&self) -> Vec<u32> {
        let mut widths = vec![COL_W as u32; self.cols as usize];
        for (i, w) in self.col_widths.iter().enumerate() {
            if i < widths.len() {
                widths[i] = *w;
            }
        }
        widths
    }

    /// A4: replace column widths (by index), clamped to cols.
    pub fn set_column_widths(&mut self, widths: Vec<u32>) {
        let mut normalized = vec![COL_W as u32; self.cols as usize];
        for (i, w) in widths.into_iter().enumerate() {
            if i < normalized.len() {
                normalized[i] = w.max(MIN_COL_W);
            }
        }
        self.col_widths = normalized;
    }

    pub(super) fn table_viewport_width(&self) -> rune::Live<f32> {
        self.table_viewport_width.clone()
    }

    /// A4: x offset of a displayed data column's left edge.
    pub fn x_of_col(&self, col: u32) -> f32 {
        self.span_width(0, col)
    }

    /// A4: total width of all data columns.
    pub fn sheet_data_width(&self) -> f32 {
        self.x_of_col(self.displayed_count())
    }

    /// A4: width of a contiguous span of data columns [from, to).
    pub fn span_width(&self, from: u32, to: u32) -> f32 {
        if to <= from {
            return 0.0;
        }
        let count = self.displayed_count();
        (from.min(count)..to.min(count))
            .map(|at| self.displayed_width(at))
            .sum()
    }

    pub fn cell(&self, row: u32, col: u32) -> String {
        if let Some(edit) = self.binary_edits.get(&(row, col)) {
            return crate::i18n::t("detail.binaryByteCount")
                .replace("{count}", &edit.replacement.len().to_string());
        }
        if let Some(value) = self.edits.get(&(row, col)) {
            return value.clone().unwrap_or_default();
        }
        self.original(row, col)
    }

    pub(crate) fn original_row(&self, row: u32) -> usize {
        self.result_rows
            .as_ref()
            .and_then(|rows| rows.get(row as usize))
            .copied()
            .unwrap_or(row as usize)
    }

    pub(crate) fn result_row_filter(&self) -> Option<&[usize]> {
        self.result_rows.as_deref()
    }

    pub(crate) fn set_result_row_filter(
        &mut self,
        query: &crate::views::result_workspace::result_table_view::cells::FindQuery,
    ) {
        use crate::views::result_workspace::result_table_view::cells::text_row_matches;
        let Some(source) = &self.source else { return };
        self.result_rows = (!query.needle.is_empty()).then(|| {
            source
                .iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    text_row_matches(row, &self.columns, query).then_some(index)
                })
                .collect()
        });
        self.rows = self.result_rows.as_ref().map_or(source.len(), Vec::len) as u32;
        self.focus = (0, 0);
        self.clear_selection();
        self.clear_find();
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
            let Some(draft) = draft else {
                return OwnedValue::Unavailable;
            };
            // An editable table's selected native TEXT may display the local
            // draft, but it must not masquerade as loaded/copyable content.
            return if self
                .detail_row_owner()
                .is_some_and(|(current, _)| current == row)
                && self.editable
                && self.read_only.is_none()
                && value.is_some()
                && matches!(kind, Some(NativeCellCopyKind::Text))
                && self
                    .column_type(col)
                    .is_some_and(|ty| ty.eq_ignore_ascii_case("TEXT"))
                && draft.len() <= 16 * 1024
                && !draft.contains('\0')
            {
                OwnedValue::StagedText(draft)
            } else {
                OwnedValue::Unavailable
            };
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
        self.load_page_with_count(
            page,
            NativeTableRowCount::Exact(u64::from(page.total_rows)),
            false,
        );
    }

    pub fn load_native_table_page(&mut self, read: &NativeTablePage) {
        self.load_page_with_count(&read.page, read.row_count, read.bounded_offset);
        self.applied_plan = read
            .applied_plan
            .clone()
            .map(|plan| (read.page.filter.clone(), plan));
        if read.cell_copy_kinds.len() == read.page.rows.len()
            && read
                .cell_copy_kinds
                .iter()
                .zip(&read.page.rows)
                .all(|(kinds, row)| {
                    kinds.len() == row.len() && row.len() == read.page.columns.len()
                })
        {
            self.cell_copy_kinds.clone_from(&read.cell_copy_kinds);
        }
        if read.column_types.len() == self.columns.len() {
            use crate::support::cell_types::{resolve_cell_type, CellType};
            self.column_types.clone_from(&read.column_types);
            self.numeric_columns = self
                .column_types
                .iter()
                .map(|ty| resolve_cell_type(Some(ty), None) == CellType::Number)
                .collect();
        }
    }

    fn load_page_with_count(
        &mut self,
        page: &datazen_ui_api::TablePage,
        row_count: NativeTableRowCount,
        bounded_offset: bool,
    ) {
        if self.editing {
            self.editing = false;
            self.editor.focused = false;
        }
        self.close_focus = None;
        self.source = Some(page.rows.clone());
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
        self.columns = page.columns.clone();
        self.displayed = None;
        self.display_revision = self.display_revision.wrapping_add(1);
        self.column_types.clear();
        self.query_column_types.clear();
        self.numeric_columns.clear();
        self.rows = page.rows.len() as u32;
        self.cols = page.columns.len() as u32;
        self.page = page.page;
        self.page_size = page.page_size;
        self.row_count = row_count;
        self.bounded_offset = bounded_offset;
        self.pk = page.primary_key.clone();
        self.sort = page.sort.as_ref().and_then(|sort| {
            page.columns
                .iter()
                .position(|name| name == &sort.column)
                .map(|index| (index as u32, sort.descending))
        });
        self.read_only = page.read_only.clone();
        self.table = Some(page.table.clone());
        self.col_widths = vec![COL_W as u32; self.cols as usize];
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

    fn mark_detail_owner_change(&mut self, before: Option<u32>) {
        if before != self.detail_owner_row() {
            self.detail_row_revision = self
                .detail_row_revision
                .checked_add(1)
                .expect("finite cell selection changes");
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

    /// Navigation coordinates can exist even though no cells are selected.
    pub fn has_selection(&self) -> bool {
        (self.selection == Selection::Rows && !self.selected_rows.is_empty())
            || (self.selection == Selection::Cells && self.rows > 0 && self.displayed_count() > 0)
    }

    pub(super) fn all_selected(&self) -> bool {
        self.selection == Selection::Rows
            && self.rows > 0
            && self.selected_rows.len() == self.rows as usize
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
        if !self.editable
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
        if !self.binary_edits.contains_key(&cell) {
            self.edits.insert(cell, Some(value));
        }
    }

    pub(super) fn commit_temporal_edit(&mut self, text: &str) {
        if self.editing && self.editable {
            self.stage_temporal_edit(self.focus, text);
            self.cancel_edit();
        }
    }

    pub(super) fn stage_temporal_edit(&mut self, cell: (u32, u32), text: &str) {
        self.edits
            .insert(cell, (!text.is_empty()).then(|| text.to_owned()));
    }

    fn original_edit_value(&self, row: u32, col: u32) -> Option<String> {
        let kind = self
            .cell_copy_kinds
            .get(self.original_row(row))
            .and_then(|cells| cells.get(col as usize));
        if matches!(kind, Some(NativeCellCopyKind::Null)) {
            None
        } else {
            Some(self.original(row, col))
        }
    }

    pub(super) fn is_table_null(&self, row: u32, col: u32) -> bool {
        if self.binary_edits.contains_key(&(row, col)) {
            return false;
        }
        match self.edits.get(&(row, col)) {
            Some(value) => value.is_none(),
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
            value.is_none() || self.original_edit_value(row, col).is_none()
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
            && self.editable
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

    /// The loaded page's value at a cell, or the POC fallback when no page is loaded.
    pub fn original(&self, row: u32, col: u32) -> String {
        self.unfiltered_cell(self.original_row(row), col)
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

    pub(crate) fn unfiltered_cell(&self, row: usize, col: u32) -> String {
        self.source
            .as_ref()
            .and_then(|rows| rows.get(row))
            .and_then(|record| record.get(col as usize))
            .cloned()
            .unwrap_or_else(|| format!("r{row}c{col}"))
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
            !self.deleted_rows.contains_key(row) && self.original_edit_value(*row, *col) != **value
        });
        let binary = self
            .binary_edits
            .keys()
            .filter(|(row, _)| !self.deleted_rows.contains_key(row));
        (edits.count() + binary.count() + self.deleted_rows.len()) as u32
    }

    /// The staged edits as one batch for the commit use case: (row, column
    /// name, value), rows numbered as the loaded page numbers them.
    pub fn staged_edits(&self) -> Vec<(u32, String, String)> {
        let mut edits: Vec<(u32, String, String)> = self
            .edits
            .iter()
            .filter_map(|((row, col), value)| {
                self.column_name(*col)
                    .zip(value.as_ref())
                    .map(|(column, value)| (*row, column.to_owned(), value.clone()))
            })
            .collect();
        edits.sort_by_key(|(row, _, _)| *row);
        edits
    }

    /// The staged edits as one commit batch (N6): each edited row addressed
    /// by the primary-key values the page showed, each change carrying the
    /// original the page loaded — the model the commit use case validates
    /// against, so a row that changed underneath fails as a stale original
    /// instead of being silently overwritten.
    pub fn commit_batch(&self) -> Option<datazen_ui_api::CellEditBatch> {
        let table = self.table_label().to_owned();
        if table.is_empty() {
            return None;
        }
        let mut staged: Vec<_> = self.edits.iter().collect();
        staged.sort_by_key(|(&cell, _)| cell);
        let mut rows: Vec<_> = self.deleted_rows.values().cloned().collect();
        for (&(row, col), value) in staged {
            if self.deleted_rows.contains_key(&row) {
                continue;
            }
            let column = self.column_name(col)?.to_owned();
            let original = self.original_edit_value(row, col);
            if original == *value {
                continue;
            }
            let entry = self.row_edit_entry(&mut rows, row);
            entry.changes.push((column, original, value.clone()));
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

    pub fn copy_tsv(&self) -> String {
        if !self.has_selection() {
            return String::new();
        }
        if self.is_row_selection() {
            let columns = (0..self.displayed_count())
                .filter_map(|at| self.displayed_raw(at))
                .collect::<Vec<_>>();
            return self
                .selected_row_indices()
                .into_iter()
                .flatten()
                .map(|row| {
                    columns
                        .iter()
                        .map(|&column| self.cell(row, column))
                        .collect::<Vec<_>>()
                        .join("\t")
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
        let (r0, r1, c0, c1) = self.rect();
        let columns = self.displayed_range(c0, c1);
        let mut lines = Vec::new();
        for r in r0..=r1 {
            let mut cells = Vec::new();
            for col in columns.clone().filter_map(|at| self.displayed_raw(at)) {
                cells.push(self.cell(r, col));
            }
            lines.push(cells.join("\t"));
        }
        lines.join("\n")
    }

    /// Paste TSV with the focus cell as the top-left. Cells outside the grid are dropped.
    pub fn paste_tsv(&mut self, text: &str) {
        if self.is_row_selection() {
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

    /// Move the column window to the horizontal scroll offset. True when the window changed,
    /// so the view has to build different cells.
    pub fn sync_scroll(&mut self) -> bool {
        let x = self.scroll_x.get().max(0.0);
        let mut origin = 0u32;
        let mut acc = 0.0f32;
        let count = self.displayed_count();
        if count == 0 {
            return false;
        }
        for c in 0..count {
            let next = acc + self.displayed_width(c);
            if next > x + 0.5 {
                origin = c;
                break;
            }
            acc = next;
            origin = c.saturating_add(1).min(count.saturating_sub(1));
        }
        let origin = origin.min(count.saturating_sub(1));
        if origin == self.origin_col {
            false
        } else {
            self.origin_col = origin;
            true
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

    fn reveal_focus(&mut self) {
        let Some(col) = self.displayed_index(self.focus.1) else {
            return;
        };
        let end = self.origin_col.saturating_add(COL_WINDOW);
        if col < self.origin_col || col >= end {
            self.origin_col = col.saturating_sub(COL_WINDOW / 2);
            self.scroll_x.set(self.x_of_col(self.origin_col));
        }
    }

    pub fn rect(&self) -> (u32, u32, u32, u32) {
        if let Some(row) = self.selected_row() {
            return (row, row, 0, self.cols.saturating_sub(1));
        }
        if self.is_row_selection() {
            let first = self.selected_rows.first().copied().unwrap_or(0);
            let last = self.selected_rows.last().copied().unwrap_or(first);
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
            return self.selected_rows.contains(&row);
        }
        let (r0, r1, c0, c1) = self.rect();
        row >= r0 && row <= r1 && col >= c0 && col <= c1
    }

    /// Legacy Query/Sync/demo shape: the first column and the existing window.
    pub fn built_columns(&self) -> Vec<u32> {
        self.built_columns_with_pin(1, None)
    }

    /// Sorted union of leading displayed positions and the virtual window.
    /// The renderer resolves each position to its raw identity before binding.
    pub(super) fn built_columns_with_pin(&self, pinned: u32, viewport: Option<f32>) -> Vec<u32> {
        let count = self.displayed_count();
        let pinned = pinned.min(count);
        let origin = self.origin_col.min(count.saturating_sub(1));
        // A measured viewport can fit more than twelve 40pt persisted columns.
        // Keep the partially visible end plus one column of horizontal overscan.
        let window = viewport.map_or(COL_WINDOW, |width| {
            (((width.max(0.0) / MIN_COL_W as f32).ceil() as u32).saturating_add(2)).max(COL_WINDOW)
        });
        let start = origin.max(pinned);
        let end = origin.saturating_add(window).min(count);
        (0..pinned).chain(start..end).collect()
    }

    /// A5: clear the active find — no hits, no highlight.
    pub fn clear_find(&mut self) {
        self.find_needle.clear();
        self.find_hits.clear();
        self.find_index = None;
    }

    /// A5: the search needle currently applied to this grid.
    pub fn find_needle(&self) -> &str {
        &self.find_needle
    }

    /// A5: total number of matching cells.
    pub fn find_hit_count(&self) -> usize {
        self.find_hits.len()
    }

    /// A5: 1-based index of the current hit, or 0 when there are no hits.
    pub fn find_current_index(&self) -> usize {
        self.find_index.map(|i| i + 1).unwrap_or(0)
    }

    /// A5: the current hit's cell, if any.
    pub fn current_find_hit(&self) -> Option<(u32, u32)> {
        self.find_index.and_then(|i| self.find_hits.get(i).copied())
    }

    /// A5: true when the cell is any match of the active find.
    pub fn is_find_hit(&self, row: u32, col: u32) -> bool {
        !self.find_hits.is_empty() && self.find_hits.contains(&(row, col))
    }

    /// A5: true when the cell is the current (navigated) match.
    pub fn is_current_find_hit(&self, row: u32, col: u32) -> bool {
        self.current_find_hit() == Some((row, col))
    }

    /// A5: recompute find hits for `needle` across the whole grid in row-major
    /// order. An empty needle clears the find. The current hit becomes the first
    /// hit at or after the focused cell (wrapping to the first hit) so navigation
    /// continues from the user's position; focus moves to that hit.
    pub fn set_find_needle(&mut self, needle: &str) {
        let needle = needle.to_owned();
        self.find_needle = needle;
        self.recompute_find_hits(true);
    }

    fn recompute_find_hits(&mut self, move_focus: bool) {
        self.find_hits.clear();
        self.find_index = None;
        let needle = self.find_needle.trim().to_owned();
        if needle.is_empty() {
            return;
        }
        let needle_lc = needle.to_lowercase();
        for r in 0..self.rows {
            for c in 0..self.cols {
                if self.cell(r, c).to_lowercase().contains(&needle_lc) {
                    self.find_hits.push((r, c));
                }
            }
        }
        if self.find_hits.is_empty() {
            return;
        }
        // Pick the first hit at/after focus so search feels anchored.
        let start = self.focus;
        let idx = self
            .find_hits
            .iter()
            .position(|&(r, c)| (r, c) >= start)
            .unwrap_or(0);
        self.find_index = Some(idx);
        if move_focus {
            self.focus_find_hit();
        }
    }

    fn focus_find_hit(&mut self) {
        if let Some((r, c)) = self.current_find_hit() {
            let before = self.detail_owner_row();
            self.anchor = (r, c);
            self.focus = (r, c);
            self.clear_row_selection_state();
            self.selection = Selection::Cells;
            self.mark_detail_owner_change(before);
            self.reveal_focus();
        }
    }

    /// A5: advance to the next hit, wrapping around. Returns true when a hit
    /// was selected.
    pub fn find_next(&mut self) -> bool {
        if self.find_hits.is_empty() {
            return false;
        }
        let next = match self.find_index {
            Some(i) => (i + 1) % self.find_hits.len(),
            None => 0,
        };
        self.find_index = Some(next);
        self.focus_find_hit();
        true
    }

    /// A5: move to the previous hit, wrapping around. Returns true when a hit
    /// was selected.
    pub fn find_prev(&mut self) -> bool {
        if self.find_hits.is_empty() {
            return false;
        }
        let len = self.find_hits.len();
        let prev = match self.find_index {
            Some(0) | None => len - 1,
            Some(i) => i - 1,
        };
        self.find_index = Some(prev);
        self.focus_find_hit();
        true
    }
}
