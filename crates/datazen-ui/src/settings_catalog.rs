//! Settings deep links and the desktop navigation order shared by the shell
//! and settings views. The web backend selects a subset of these identifiers.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsSectionDef {
    pub id: &'static str,
    pub label_key: &'static str,
    pub group: &'static str,
}

const APP: &str = "app";
const INTEGRATION: &str = "integration";
pub const SETTINGS_NAV_GROUPS: [(&str, &str); 2] = [
    (APP, "settings.nav.group.app"),
    (INTEGRATION, "settings.nav.group.integration"),
];

macro_rules! sections {
    ($($id:literal => ($label:literal, $group:ident),)+) => {
        pub(crate) const DESKTOP_SETTINGS_SECTIONS: &[&str] = &[$($id,)+];
        pub const SETTINGS_SECTIONS: [SettingsSectionDef; DESKTOP_SETTINGS_SECTIONS.len()] = [
            $(SettingsSectionDef { id: $id, label_key: $label, group: $group },)+
        ];
    };
}

sections! {
    "general" => ("settings.general", APP),
    "appearance" => ("settings.appearance", APP),
    "dataBrowsing" => ("settings.dataBrowsing", APP),
    "editor" => ("settings.editor", APP),
    "behavior" => ("settings.behavior", APP),
    "logging" => ("settings.logging", APP),
    "ai" => ("common.aiAssistant", INTEGRATION),
    "prompts" => ("settings.prompts", INTEGRATION),
    "mcpServer" => ("settings.mcp.title", INTEGRATION),
    "mcpClient" => ("settings.mcpClient.title", INTEGRATION),
    "tunnels" => ("settings.tunnels.title", INTEGRATION),
    "extensions" => ("settings.extensions.title", INTEGRATION),
}

pub fn parse_settings_section(value: &str) -> &'static str {
    SETTINGS_SECTIONS
        .iter()
        .find(|section| section.id == value)
        .map(|section| section.id)
        .unwrap_or("general")
}
