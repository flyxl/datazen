//! Native connection navigator folders. No paths, credentials or editable
//! full-profile documents cross this boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeFolderView {
    pub names: Vec<String>,
    /// Stable connection ID and its exact case-sensitive folder label.
    pub memberships: Vec<(String, String)>,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeFolderOutcome { Applied, Unchanged, InvalidName, MissingSource, Stale }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeFolderError { Unavailable, MissingSource }

pub trait NativeConnectionFolders {
    /// Refreshing the navigator never invalidates or opens a dialog draft.
    fn snapshot(&self) -> Result<NativeFolderView, NativeFolderError>;
    /// Called on opening a dialog, not every render. Supersedes an older
    /// draft on this adapter. A token can be submitted at most once.
    fn begin(&self, intent: NativeFolderIntent) -> Result<NativeFolderDraft, NativeFolderError>;
    fn cancel(&self, token: &str);
    fn submit(&self, token: &str, new_name: &str) -> Result<NativeFolderOutcome, NativeFolderError>;
}
