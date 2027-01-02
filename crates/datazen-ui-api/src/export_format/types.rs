pub const SQL_INSERT_BATCH_SIZE: usize = 500;

pub const XLSX_MIME_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextExportResult<Metadata = String> {
    pub content: String,
    pub extension: Metadata,
    pub mime_type: Metadata,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryExportResult<Metadata = String> {
    pub data_base64: String,
    pub extension: Metadata,
    pub mime_type: Metadata,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportFormatError {
    NoColumns,
    SqlUpdateRequiresVerifiedSource,
    BinaryFormatNotText(crate::ExportDataFormat),
}

impl ExportFormatError {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NoColumns => "export needs at least one column",
            Self::SqlUpdateRequiresVerifiedSource => {
                "SQL UPDATE requires a verified physical table read."
            }
            Self::BinaryFormatNotText(_) => "binary format cannot be formatted as text",
        }
    }
}
