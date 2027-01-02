//! Shared table pages, typed presentation provenance, and staged grid edits.

use crate::{NativeAppliedTablePlan, NativeTableRowCount};

/// One sort column: ascending first, `descending` flips it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnSort {
    pub column: String,
    pub descending: bool,
}

/// One text filter: rows whose `column` contains `contains` stay.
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
    /// Rows in the whole table, not only this page. Footers page over it.
    pub total_rows: u32,
    /// The sort this page was opened with, echoed back for display.
    pub sort: Option<ColumnSort>,
    /// The filter this page was opened with, echoed back for display.
    pub filter: Option<ColumnFilter>,
    /// The table's primary-key column names, in key order (N6). The memory
    /// port's pages carry none; the live host's reads carry the driver's
    /// answer, and the grid's commit batch addresses rows by them.
    pub primary_key: Vec<String>,
    /// Why the page cannot be edited; None means writable.
    pub read_only: Option<String>,
}

impl TablePage {
    /// A stateless read-only result. Table ownership, sort and paging are not
    /// inherited from the source; callers retain column types and NULLs separately.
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

/// Local native page presentation provenance. Only Null and Text are
/// clipboard-eligible; BinaryPreview carries authenticated original bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeCellCopyKind {
    Unsupported,
    Null,
    Text,
    /// Typed delivered number/boolean, display only, never clipboard/edit.
    Scalar,
    BinaryPreview(std::sync::Arc<[u8]>),
}

// Bounds on the sparse, non-serialized preview payload, not on table reads.
pub const NATIVE_BINARY_PREVIEW_CELL_BYTES: usize = 4 * 1024;
pub const NATIVE_BINARY_PREVIEW_PAGE_BYTES: usize = 64 * 1024;
pub const NATIVE_BINARY_PREVIEW_PAGE_CELLS: usize = 64;

/// An interactive desktop table page; legacy and query/result pages do not
/// need a count-quality or offset-continuation channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeTablePage {
    pub page: TablePage,
    pub applied_plan: Option<NativeAppliedTablePlan>,
    /// Exact row/column shape of the same driver page, or empty if unknown.
    pub cell_copy_kinds: Vec<Vec<NativeCellCopyKind>>,
    /// The actual typed page has complete, unique primitive primary keys.
    /// UI affordance only; the host rechecks its own current read receipt.
    pub primitive_identity_proven: bool,
    /// Driver-declared SQL types from the same scoped table read, in the exact
    /// order of `page.columns`. Empty means the adapter has no metadata;
    /// a blank entry means the driver did not declare a type for that column.
    pub column_types: Vec<String>,
    pub row_count: NativeTableRowCount,
    /// The read is part of a bounded offset walk, not an unpaged result or a
    /// cursor continuation. Whether another page is possible also depends on
    /// the number of rows returned.
    pub bounded_offset: bool,
}

/// The grid's staged edits as one commit batch (N6): the rows the page
/// showed, addressed by the table's primary key, with the original values
/// the page loaded. The original contributes to the plan's snapshot; a live
/// non-key compare-and-swap is a separate Core write contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditBatch {
    pub table: String,
    /// The page the rows are numbered on, echoed so the host can name the
    /// read the batch belongs to.
    pub page: u32,
    pub page_size: u32,
    pub sort: Option<ColumnSort>,
    pub filter: Option<ColumnFilter>,
    pub rows: Vec<RowEdit>,
    /// At least one actual Detail bulk draft requires the exact typed page.
    /// The host never accepts the UI's proof bit as write authority.
    pub requires_typed_page: bool,
}

/// Identity of the exact plan confirmed by the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditReview {
    pub fingerprint: String,
    pub config_revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellEditPreview {
    pub review: CellEditReview,
    pub plan_fingerprint: String,
    pub updates: Vec<(String, Vec<String>)>,
    pub deletes: Vec<(String, Vec<String>)>,
    pub warnings: Vec<(String, String)>,
}

/// An exact binary replacement captured from a native file selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryCellEdit {
    pub column: String,
    pub original: BinaryCellOriginal,
    pub replacement: std::sync::Arc<[u8]>,
}

/// Exact original bytes are only retained for the bounded grid preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BinaryCellOriginal {
    Null,
    Bytes(std::sync::Arc<[u8]>),
    Unavailable,
}

/// File types accepted by the binary-cell picker.
pub const NATIVE_BINARY_CELL_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "ico", "pdf", "bin", "dat", "txt", "json",
    "xml", "md", "sql", "zip", "gz",
];

/// Maximum payload read from a file selected for a single binary cell.
pub const NATIVE_BINARY_CELL_FILE_BYTES: usize = 16 * 1024 * 1024;

/// One edited row of the loaded page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowEdit {
    /// The row's index on the loaded page.
    pub index: u32,
    /// The row's primary-key values, PK column name → the value the page
    /// showed. Empty only when the table has no primary key — a commit the
    /// host will refuse.
    pub identity: Vec<(String, String)>,
    /// The changed columns: (column, the original value the page showed, the
    /// staged value). `None` is SQL NULL; an empty string is `Some("")`.
    pub changes: Vec<(String, Option<String>, Option<String>)>,
    /// Original row values for a staged deletion. A delete carries no column writes.
    pub delete_originals: Option<Vec<(String, Option<String>)>>,
    pub binary_changes: Vec<BinaryCellEdit>,
}
