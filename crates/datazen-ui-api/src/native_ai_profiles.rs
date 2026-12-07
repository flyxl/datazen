//! Local model configuration used by Rune Settings and the AI Workflow panel.

use crate::{AiModelProfile, AiSettingsConfig, PromptTemplate};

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
    SaveContext {
        expected_instructions: String,
        expected_templates: Vec<PromptTemplate>,
        instructions: String,
        templates: Vec<PromptTemplate>,
    },
    Duplicate(String),
    SetDefault(String),
    Delete(String),
}

pub type NativeAiProfiles = Result<AiSettingsConfig, NativeAiProfileError>;

/// A desktop request receipt, never proof that a file manager rendered.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ContextOpenStatus { Pending, Accepted, Cancelled, Refused }

/// Native Settings does not pass provider secrets, URLs or free-form profile metadata.
pub enum LocalModelAction { Fetch, Validate(String) }
pub enum LocalModelReply { Models(Vec<String>), CatalogReachable, Unavailable }
pub type LocalModelDelivery = std::sync::mpsc::Receiver<LocalModelReply>;
