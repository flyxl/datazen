
use crate::{NativeAppliedTablePlan, NativeTableRowCount};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnSort {
    pub column: String,
    pub descending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnFilter {
    pub column: String,
    pub contains: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePage {
    pub table: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub page: u32,
    pub page_size: u32,
    pub total_rows: u32,
    pub sort: Option<ColumnSort>,
    pub filter: Option<ColumnFilter>,
    pub primary_key: Vec<String>,
    pub read_only: Option<String>,
}

impl TablePage {
    pub fn read_only_query_result(columns: Vec<String>, rows: Vec<Vec<String>>) -> Self {
        let total = rows.len() as u32;
        Self {
            table: "result".into(),
            columns,
            rows,
            page: 0,
            page_size: total.max(1),
            total_rows: total,
            sort: None,
            filter: None,
            primary_key: Vec::new(),
            read_only: Some("query result".into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeCellCopyKind {
    Unsupported,
    Null,
    Text,
    Scalar,
    BinaryPreview(std::sync::Arc<[u8]>),
}

pub const NATIVE_BINARY_PREVIEW_CELL_BYTES: usize = 4 * 1024;
pub const NATIVE_BINARY_PREVIEW_PAGE_BYTES: usize = 64 * 1024;
pub const NATIVE_BINARY_PREVIEW_PAGE_CELLS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeTablePage {
    pub page: TablePage,
    pub applied_plan: Option<NativeAppliedTablePlan>,
    pub cell_copy_kinds: Vec<Vec<NativeCellCopyKind>>,
    pub primitive_identity_proven: bool,
    pub column_types: Vec<String>,
    pub row_count: NativeTableRowCount,
    pub bounded_offset: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditBatch {
    pub table: String,
    pub page: u32,
    pub page_size: u32,
    pub sort: Option<ColumnSort>,
    pub filter: Option<ColumnFilter>,
    pub rows: Vec<RowEdit>,
    pub requires_typed_page: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditReview {
    pub fingerprint: String,
    pub config_revision: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlannedStatement {
    pub sql_template: String,
    pub parameter_summary: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangeWarning {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditPreview {
    pub review: CellEditReview,
    pub plan_fingerprint: String,
    pub updates: Vec<PlannedStatement>,
    pub deletes: Vec<PlannedStatement>,
    pub warnings: Vec<ChangeWarning>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryCellEdit {
    pub column: String,
    pub original: BinaryCellOriginal,
    pub replacement: std::sync::Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BinaryCellOriginal {
    Null,
    Bytes(std::sync::Arc<[u8]>),
    Unavailable,
}

pub const NATIVE_BINARY_CELL_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico", "pdf", "bin", "dat", "txt", "json",
    "xml", "md", "sql", "zip", "gz",
];

pub const NATIVE_BINARY_CELL_FILE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowEdit {
    pub index: u32,
    pub identity: Vec<(String, String)>,
    pub changes: Vec<(String, Option<String>, Option<String>)>,
    pub delete_originals: Option<Vec<(String, Option<String>)>>,
    pub binary_changes: Vec<BinaryCellEdit>,
}
