
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::chat::AiLoadedSkill;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSkillsSettings {
    pub enabled: bool,
    pub custom_dir: Option<String>,
    pub auto_use: bool,
    pub selected: Vec<String>,
}

pub const DEFAULT_AI_SKILLS_SETTINGS: AiSkillsSettings = AiSkillsSettings {
    enabled: false,
    custom_dir: None,
    auto_use: false,
    selected: Vec::new(),
};

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AiSkillSource {
        User => "user",
        Custom => "custom",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSkillSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source: AiSkillSource,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSkillContent {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source: AiSkillSource,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub content: String,
    pub resources: Vec<String>,
    pub metadata: BTreeMap<String, String>,
}

pub fn normalize_ai_skills_settings(skills: Option<&serde_json::Value>) -> AiSkillsSettings {
    let mut out = DEFAULT_AI_SKILLS_SETTINGS;
    let Some(obj) = skills.and_then(serde_json::Value::as_object) else {
        return out;
    };
    out.enabled = obj.get("enabled") == Some(&serde_json::Value::Bool(true));
    out.auto_use = obj.get("autoUse") == Some(&serde_json::Value::Bool(true));
    out.custom_dir = match obj.get("customDir") {
        Some(serde_json::Value::String(dir)) => Some(dir.clone()),
        _ => None,
    };
    out.selected = match obj.get("selected") {
        Some(serde_json::Value::Array(items)) => {
            let mut seen = Vec::new();
            for item in items {
                if let serde_json::Value::String(id) = item {
                    if !seen.contains(id) {
                        seen.push(id.clone());
                    }
                }
            }
            seen
        }
        _ => Vec::new(),
    };
    out
}

pub fn normalize_loaded_skills(value: &serde_json::Value, now_iso: &str) -> Vec<AiLoadedSkill> {
    let Some(entries) = value.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries {
        let Some(record) = entry.as_object() else {
            continue;
        };
        let name = match record.get("name") {
            Some(serde_json::Value::String(name)) if !name.trim().is_empty() => name.clone(),
            _ => continue,
        };
        let string_leg = |key: &str| -> Option<String> {
            match record.get(key) {
                Some(serde_json::Value::String(value)) => Some(value.clone()),
                _ => None,
            }
        };
        let loaded_at = record
            .get("loadedAt")
            .and_then(|value| value.as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| now_iso.to_owned());
        out.push(AiLoadedSkill {
            id: string_leg("id"),
            name,
            source: string_leg("source"),
            loaded_at,
        });
    }
    out
}

#[cfg(test)]
mod tests;
