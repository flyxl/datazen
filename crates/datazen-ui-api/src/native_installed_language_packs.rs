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
