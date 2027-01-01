use super::DataGrid;

impl DataGrid {
    pub(crate) fn load_table_page_with_column_sizing_owned(
        &mut self,
        read: datazen_ui_api::NativeTablePage,
    ) {
        let previous = (self.table_label() == read.page.table
            && self.columns == read.page.columns
            && self.column_types == read.column_types)
            .then(|| std::mem::take(&mut self.col_widths));
        self.load_native_table_page_owned(read);
        let widths = previous.unwrap_or_else(|| self.measured_widths(Self::column_type));
        self.set_column_widths(widths);
    }

    pub(crate) fn size_query_columns(&mut self) {
        self.set_column_widths(self.measured_widths(Self::query_column_type));
    }

    fn measured_widths(&self, column_type: fn(&Self, u32) -> Option<&str>) -> Vec<u32> {
        use crate::hooks::use_column_resize::{compute_initial_column_widths, ColumnWidthInput};

        let columns = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, name)| ColumnWidthInput::new(name, column_type(self, index as u32)))
            .collect::<Vec<_>>();
        compute_initial_column_widths(&columns, self.source.as_deref().unwrap_or_default())
            .into_iter()
            .map(|width| width.round() as u32)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::DataGrid;
    use datazen_ui_api::{NativeTablePage, NativeTableRowCount, TablePage};

    #[test]
    fn rows_keep_measured_and_dragged_widths_until_the_table_or_columns_change() {
        let mut grid = DataGrid::new();
        let mut read = NativeTablePage {
            page: TablePage {
                table: "orders".into(),
                columns: vec!["name".into()],
                rows: vec![vec!["ab".into()]],
                page: 0,
                page_size: 1,
                total_rows: 2,
                sort: None,
                filter: None,
                primary_key: Vec::new(),
                read_only: None,
            },
            column_types: vec!["TEXT".into()],
            row_count: NativeTableRowCount::Exact(2),
            primitive_identity_proven: false,
            bounded_offset: true,
            applied_plan: None,
            cell_copy_kinds: Vec::new(),
        };
        grid.load_table_page_with_column_sizing_owned(read.clone());
        assert_eq!(grid.column_widths(), [150]);
        read.page.page = 1;
        read.page.rows[0][0] = "x".repeat(80);
        grid.load_table_page_with_column_sizing_owned(read.clone());
        assert_eq!(grid.column_widths(), [150]);
        grid.set_col_w(0, 205);
        let resized_allocation = grid.col_widths.as_ptr();
        grid.load_table_page_with_column_sizing_owned(read.clone());
        assert_eq!(grid.column_widths(), [205]);
        assert!(std::ptr::eq(grid.col_widths.as_ptr(), resized_allocation),
                "same-schema page owns its existing width allocation");
        read.page.columns[0] = "description".into();
        grid.load_table_page_with_column_sizing_owned(read.clone());
        assert_eq!(grid.column_widths(), [400]);
        read.page.rows[0][0] = "short".into();
        read.column_types[0] = "JSON".into();
        grid.load_table_page_with_column_sizing_owned(read.clone());
        assert_eq!(grid.column_widths(), [260]);
        grid.set_col_w(0, 175);
        read.page.table = "archive".into();
        grid.load_table_page_with_column_sizing_owned(read.clone());
        assert_eq!(grid.column_widths(), [260]);
    }
}
