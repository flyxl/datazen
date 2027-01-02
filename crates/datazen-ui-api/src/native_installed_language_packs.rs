#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeInstalledLanguagePack {
    pub code: String,
    pub label: String,
    pub version: String,
    pub message_count: usize,
    pub author: Option<String>,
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
