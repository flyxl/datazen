
use crate::{
    types::wapp::WappSummary, AiMemorySettings, AiModelProfile, AiSettingsConfig, AiSkillsSettings,
    PromptTemplate,
};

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
        existing_id: Option<String>,
    },
    SaveContext {
        expected_instructions: String,
        expected_templates: Vec<PromptTemplate>,
        instructions: String,
        templates: Vec<PromptTemplate>,
    },
    SaveSkills {
        expected_skills: Option<AiSkillsSettings>,
        skills: AiSkillsSettings,
    },
    SaveMemory {
        expected_memory: AiMemorySettings,
        memory: AiMemorySettings,
    },
    Duplicate(String),
    SetDefault(String),
    Delete(String),
}

pub type NativeAiProfiles = Result<AiSettingsConfig, NativeAiProfileError>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeAiToolBridgeSettings {
    pub plugin_ids: Vec<String>,
    pub plugins: Vec<WappSummary>,
    pub workflow_ids: Vec<String>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ContextOpenStatus {
    Pending,
    Accepted,
    Cancelled,
    Refused,
}

pub enum LocalModelAction {
    Fetch,
    Validate(String),
}
pub enum LocalModelReply {
    Models(Vec<String>),
    CatalogReachable,
    Unavailable,
}
pub type LocalModelDelivery = std::sync::mpsc::Receiver<LocalModelReply>;
