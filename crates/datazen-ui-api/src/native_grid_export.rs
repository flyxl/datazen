use std::path::PathBuf;

use crate::{native_batch_export::DataFormat, NativeStructureTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub connection: String,
    pub session: u32,
    pub generation: u32,
    pub table: String,
    pub bound: Option<NativeStructureTarget>,
}

pub enum Scope {
    Loaded(Vec<usize>),
    Entire,
    Filtered,
}

pub struct Request {
    pub page: Page,
    pub scope: Scope,
    pub columns: Vec<String>,
    pub format: DataFormat,
    pub path: PathBuf,
}
