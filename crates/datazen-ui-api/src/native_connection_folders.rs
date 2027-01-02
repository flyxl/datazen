#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeFolderView {
    pub names: Vec<String>,
    pub deletable_names: Vec<String>,
    pub memberships: Vec<(String, String)>,
    pub navigator: Option<Vec<NativeNavigatorEntry>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeNavigatorEntry {
    pub id: String,
    pub group: Option<String>,
    pub pinned: bool,
    pub last_connected_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeNavigatorEdit {
    Pin {
        id: String,
        pinned: bool,
    },
    Move {
        id: String,
        group: Option<String>,
        ordered_ids: Option<Vec<String>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeFolderDraft {
    pub token: String,
    pub view: NativeFolderView,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeFolderIntent {
    Create,
    Rename { from: String },
    Delete { name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeFolderOutcome {
    Applied,
    Unchanged,
    InvalidName,
    MissingSource,
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeFolderError {
    Unavailable,
    MissingSource,
}

pub trait NativeConnectionFolders {
    fn snapshot(&self) -> Result<NativeFolderView, NativeFolderError>;
    fn edit_navigator(
        &self,
        _expected: &NativeFolderView,
        _edit: &NativeNavigatorEdit,
    ) -> Result<NativeFolderOutcome, NativeFolderError> {
        Err(NativeFolderError::Unavailable)
    }
    fn begin(&self, intent: NativeFolderIntent) -> Result<NativeFolderDraft, NativeFolderError>;
    fn cancel(&self, token: &str);
    fn confirm_delete(&self, _token: &str) -> Result<NativeFolderOutcome, NativeFolderError> {
        Err(NativeFolderError::Unavailable)
    }
    fn submit(&self, token: &str, new_name: &str)
        -> Result<NativeFolderOutcome, NativeFolderError>;
}
