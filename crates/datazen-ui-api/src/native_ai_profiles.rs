//! Local model configuration used by Rune Settings and the AI Workflow panel.

use crate::{AiModelProfile, AiSettingsConfig};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeAiProfileError {
    Unsupported,
    Unreadable,
    Unwritable,
    Invalid,
    Stale,
}

pub enum NativeAiProfileEdit {
    Save {
        profile: AiModelProfile,
        /// The editor's existing row. New identities are assigned by the host.
        existing_id: Option<String>,
    },
    Duplicate(String),
    SetDefault(String),
    Delete(String),
}

pub type NativeAiProfiles = Result<AiSettingsConfig, NativeAiProfileError>;
