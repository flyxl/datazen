//! Desktop operations owned by the active table or view toolbar.

use crate::NamedView;
use std::path::PathBuf;

pub enum NamedViewRequest {
    List,
    Save(NamedView),
    RenameOverwriting {
        view: NamedView,
        replaced_id: String,
    },
    Delete(String),
    Import(PathBuf),
    Export(PathBuf),
}

pub struct NamedViewReply {
    pub views: Vec<NamedView>,
    pub imported: Option<usize>,
}
