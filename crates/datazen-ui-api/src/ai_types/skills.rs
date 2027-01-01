//! Skills settings and skill listings — React `types/ai.ts` lines 85–116,
//! plus the two pure normalizers of `lib/aiSkills.ts` (T228's dependency
//! leg, ported with it: the directory-scanning half of that file stays with
//! the host-side port that owns the filesystem).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::chat::AiLoadedSkill;

/// React `AiSkillsSettings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSkillsSettings {
    /// Master switch; skills remain invisible and untoolable when false.
    pub enabled: bool,
    /// One optional directory in addition to `~/.agents/skills`.
    /// `string | null` (required-but-nullable): `None` serializes as an
    /// explicit `null`, and the key must be present on the wire.
    pub custom_dir: Option<String>,
    /// Off by default: no skill listing/body is injected automatically.
    pub auto_use: bool,
    /// Explicitly selected stable skill ids used while `autoUse` is false.
    pub selected: Vec<String>,
}

/// React `defaultAiSkillsSettings` — the exact literal object.
pub const DEFAULT_AI_SKILLS_SETTINGS: AiSkillsSettings = AiSkillsSettings {
    enabled: false,
    custom_dir: None,
    auto_use: false,
    selected: Vec::new(),
};

wire_enum! {
    /// React `AiSkillSummary.source = 'user' | 'custom'` — where the skill was
    /// found: the user directory or the custom directory.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "lowercase")]
    pub enum AiSkillSource {
        User => "user",
        Custom => "custom",
    }
}

/// React `AiSkillSummary` — one discoverable skill, as the listing shows it.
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

/// React `AiSkillContent extends AiSkillSummary` — the summary plus the
/// loaded body. React expresses this with interface extension; the wire
/// JSON carries the base fields at the top level, so the Rust twin
/// flattens them (same shape `AiSessionDetail` takes over
/// `AiSessionSummary` in [`super::chat`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSkillContent {
    // ── AiSkillSummary (flattened base) ──
    pub id: String,
    pub name: String,
    pub description: String,
    pub source: AiSkillSource,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    // ── AiSkillContent's own fields ──
    pub content: String,
    /// Resource paths declared by the skill (`resources/` entries).
    pub resources: Vec<String>,
    /// Front-matter metadata. `Record<string, string>` → `BTreeMap`: JS
    /// object key order is insertion order, but this map is looked up by
    /// key, so the sorted iteration is inert on the wire semantic.
    pub metadata: BTreeMap<String, String>,
}

/// React `normalizeAiSkillsSettings` — fill fields omitted by configs
/// written before T17: the defaults carry, the booleans only trust `true`,
/// `customDir` only a string, and `selected` keeps its first occurrence of
/// each string (a `new Set` over the string filter — duplicate ids and
/// non-string junk die).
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

/// React `normalizeLoadedSkills` — read session metadata written by this
/// version or an older one: an array of entries keeps the ones with a
/// non-blank `name`, filling `id`/`source`/`loadedAt` legs that are absent
/// or not strings (`loadedAt`'s `new Date().toISOString()` default takes the
/// caller-supplied now — this crate is wasm-pure with no clock of its own,
/// the `MetadataClock` ruling).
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
