//! Loaded page metadata, pagination and atomic snapshot replacement.
use super::DataGrid;
use datazen_ui_api::{NativeTablePage, NativeTableRowCount};

impl DataGrid {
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

    /// The loaded page's sort, in the port's vocabulary (N6's batch echo).
    pub(super) fn sort_name(&self) -> Option<datazen_ui_api::ColumnSort> {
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
}
