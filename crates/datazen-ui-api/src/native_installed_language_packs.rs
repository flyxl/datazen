#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeInstalledLanguagePack {
    pub code: String,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeInstalledLanguagePacksError {
    Unsupported,
    UnreadableDirectory,
    InvalidInstalledPack,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeLanguagePackPreview {
    pub code: String,
    pub label: String,
    pub version: String,
    pub messages: usize,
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
