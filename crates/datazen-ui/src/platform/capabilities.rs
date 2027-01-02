
use crate::settings_catalog::{DESKTOP_SETTINGS_SECTIONS, SETTINGS_SECTIONS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionSource {
    HostApp,
    BuildConstant,
    Http,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformCapabilities {
    pub settings_sections: &'static [&'static str],
    pub updater: bool,
    pub version_source: VersionSource,
}

pub const WEB_SETTINGS_SECTIONS: &[&str] = &[
    "general",
    "appearance",
    "dataBrowsing",
    "editor",
    "behavior",
];

pub const DESKTOP_CAPABILITIES: PlatformCapabilities = PlatformCapabilities {
    settings_sections: DESKTOP_SETTINGS_SECTIONS,
    updater: true,
    version_source: VersionSource::HostApp,
};

pub const WEB_CAPABILITIES: PlatformCapabilities = PlatformCapabilities {
    settings_sections: WEB_SETTINGS_SECTIONS,
    updater: false,
    version_source: VersionSource::BuildConstant,
};

pub fn desktop_sections_match_settings() -> bool {
    SETTINGS_SECTIONS.len() == DESKTOP_SETTINGS_SECTIONS.len()
        && SETTINGS_SECTIONS
            .iter()
            .zip(DESKTOP_SETTINGS_SECTIONS)
            .all(|(section, id)| section.id == *id)
}
