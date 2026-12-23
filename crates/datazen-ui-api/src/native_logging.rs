//! Native startup log path configuration shared by the Rune UI and desktop host.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeLogPath {
    /// The persisted custom path. An empty value selects the default directory.
    pub configured: String,
    /// The resolved default path shown as the input placeholder.
    pub default: String,
}
