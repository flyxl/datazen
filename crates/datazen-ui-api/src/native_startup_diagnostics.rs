
#[derive(Clone, PartialEq, Eq)]
pub enum NativeStartupDiagnosticsStatus {
    NotConfigured { enable_token: Option<String> },
    Disabled { enable_token: Option<String> },
    Enabled { disable_token: Option<String> },
    Busy,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeStartupDiagnosticsWrite {
    Saved,
    SavedDurabilityUnknown,
    Unchanged,
    Busy,
    Stale,
    Unavailable,
}
