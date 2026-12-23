//! Native connection navigator folders. No paths, credentials or editable
//! full-profile documents cross this boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeFolderView {
    pub names: Vec<String>,
    /// Exact saved groups the adapter can safely remove.
    pub deletable_names: Vec<String>,
    /// Stable connection ID and its exact case-sensitive folder label.
    pub memberships: Vec<(String, String)>,
    /// Persisted display order with non-sensitive Navigator metadata.
    /// Adapters without a writable Navigator inventory leave this absent.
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
    /// Refreshing the navigator never invalidates or opens a dialog draft.
    fn snapshot(&self) -> Result<NativeFolderView, NativeFolderError>;
    /// Compare the displayed inventory under the repository's write lock.
    /// Moving and reordering take effect together.
    fn edit_navigator(
        &self,
        _expected: &NativeFolderView,
        _edit: &NativeNavigatorEdit,
    ) -> Result<NativeFolderOutcome, NativeFolderError> {
        Err(NativeFolderError::Unavailable)
    }
    /// Called on opening a dialog, not every render. Supersedes an older
    /// draft on this adapter. A token can be submitted at most once.
    fn begin(&self, intent: NativeFolderIntent) -> Result<NativeFolderDraft, NativeFolderError>;
    fn cancel(&self, token: &str);
    /// Remove the reviewed group and ungroup its members in one write.
    fn confirm_delete(&self, _token: &str) -> Result<NativeFolderOutcome, NativeFolderError> {
        Err(NativeFolderError::Unavailable)
    }
    fn submit(&self, token: &str, new_name: &str)
        -> Result<NativeFolderOutcome, NativeFolderError>;
}
