#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeInstalledLanguagePack {
    pub code: String,
    pub label: String,
    pub version: String,
    /// The sum across domains, including valid keys repeated in different domains.
    pub message_count: usize,
    pub author: Option<String>,
    /// Host identity of the installed directory, when reviewed removal is available.
    pub removal_revision: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeInstalledLanguagePacksError {
    Unsupported,
    UnreadableDirectory,
    InvalidInstalledPack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeLanguagePackRemovalError {
    Unsupported,
    StaleReview,
    SettingsUnavailable,
    CatalogUnavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeLanguagePackPreview {
    pub code: String,
    pub label: String,
    pub version: String,
    pub author: Option<String>,
    pub messages: usize,
    pub domains: Vec<(String, usize)>,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeLanguagePackPreviewError {
    Unsupported,
    Unreadable,
    Invalid,
}

/// A single reviewed package in the native host. No file path is accepted
/// when confirming this receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeLanguagePackInstallReview {
    pub token: String,
    pub preview: NativeLanguagePackPreview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeLanguagePackInstallError {
    Unsupported,
    Unreadable,
    Invalid,
    StaleReview,
    AlreadyInstalled,
}
