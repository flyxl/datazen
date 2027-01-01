use std::collections::BTreeMap;

/// The two Execute Statement bindings actually routed by native SQL pages.
/// This is one action under React's `customKeymap.execute`, not a preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NativeExecuteShortcut {
    #[default]
    ModEnter,
    ModR,
}

impl NativeExecuteShortcut {
    pub const OPTIONS: [Self; 2] = [Self::ModEnter, Self::ModR];

    pub fn wire(self) -> &'static str {
        match self {
            Self::ModEnter => "Mod-Enter",
            Self::ModR => "Mod-r",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        Self::OPTIONS
            .into_iter()
            .find(|binding| binding.wire().eq_ignore_ascii_case(value.trim()))
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum KeymapPreset {
        Default => "default",
        Dbeaver => "dbeaver",
        Navicat => "navicat",
    }
}

impl Default for KeymapPreset {
    fn default() -> Self {
        Self::Default
    }
}

impl KeymapPreset {
    pub fn from_value(value: &str) -> Self {
        Self::parse(value).unwrap_or_default()
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "default" => Some(Self::Default),
            "dbeaver" => Some(Self::Dbeaver),
            "navicat" => Some(Self::Navicat),
            _ => None,
        }
    }
}

/// Persisted keymap values the Native Settings page can edit. Unknown custom
/// action ids remain in the map so editing a known action cannot discard
/// settings written by a newer host version.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NativeKeymapSettings {
    pub preset: KeymapPreset,
    pub custom: BTreeMap<String, String>,
}

impl NativeKeymapSettings {
    pub fn binding(&self, action: KeymapAction) -> String {
        get_action_shortcut(action, self.preset.as_str(), &self.custom)
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum KeymapAction {
        Execute => "execute",
        ExecuteAll => "executeAll",
        NewQuery => "newQuery",
        CloseTab => "closeTab",
        SaveQuery => "saveQuery",
        FormatSql => "formatSql",
    }
}

pub const KEYMAP_ACTIONS: [(KeymapAction, &str); 6] = [
    (KeymapAction::Execute, "keymap.action.execute"),
    (KeymapAction::ExecuteAll, "keymap.action.executeAll"),
    (KeymapAction::NewQuery, "keymap.action.newQuery"),
    (KeymapAction::CloseTab, "keymap.action.closeTab"),
    (KeymapAction::SaveQuery, "keymap.action.saveQuery"),
    (KeymapAction::FormatSql, "keymap.action.formatSql"),
];

pub const KEYMAP_PRESETS: [(&str, [(KeymapAction, &str); 6]); 3] = [
    (
        "default",
        [
            (KeymapAction::Execute, "Mod-Enter"),
            (KeymapAction::ExecuteAll, "Mod-Shift-Enter"),
            (KeymapAction::NewQuery, "Mod-n"),
            (KeymapAction::CloseTab, "Mod-w"),
            (KeymapAction::SaveQuery, "Mod-s"),
            (KeymapAction::FormatSql, "Mod-Shift-f"),
        ],
    ),
    (
        "dbeaver",
        [
            (KeymapAction::Execute, "Mod-Enter"),
            (KeymapAction::ExecuteAll, "Alt-x"),
            (KeymapAction::NewQuery, "Ctrl-]"),
            (KeymapAction::CloseTab, "Mod-w"),
            (KeymapAction::SaveQuery, "Mod-s"),
            (KeymapAction::FormatSql, "Ctrl-Shift-f"),
        ],
    ),
    (
        "navicat",
        [
            (KeymapAction::Execute, "Mod-r"),
            (KeymapAction::ExecuteAll, "Mod-Shift-r"),
            (KeymapAction::NewQuery, "Mod-q"),
            (KeymapAction::CloseTab, "Mod-w"),
            (KeymapAction::SaveQuery, "Mod-s"),
            (KeymapAction::FormatSql, "Mod-Shift-f"),
        ],
    ),
];

fn preset_bindings(preset: &str) -> &'static [(KeymapAction, &'static str); 6] {
    KEYMAP_PRESETS
        .iter()
        .find(|(name, _)| *name == preset)
        .map(|(_, bindings)| bindings)
        .unwrap_or(&KEYMAP_PRESETS[0].1)
}

impl KeymapAction {
    pub fn preset_binding(self, preset: &str) -> &'static str {
        preset_bindings(preset)
            .iter()
            .find(|(candidate, _)| *candidate == self)
            .map(|(_, shortcut)| *shortcut)
            .unwrap_or(KEYMAP_PRESETS[0].1[0].1)
    }
}

pub fn get_action_shortcut(
    action: KeymapAction,
    preset: &str,
    custom: &BTreeMap<String, String>,
) -> String {
    match custom.get(action.as_str()) {
        Some(value) if !value.is_empty() => value.clone(),
        _ => action.preset_binding(preset).to_owned(),
    }
}

pub fn to_shortcut_hook_format(key: &str) -> String {
    key.split('-')
        .map(|part| part.trim().to_lowercase())
        .collect::<Vec<_>>()
        .join("+")
}

fn canonical_code_mirror(part: &str) -> String {
    let lower = part.trim().to_lowercase();
    match lower.as_str() {
        "mod" => "Mod".to_owned(),
        "ctrl" => "Ctrl".to_owned(),
        "alt" => "Alt".to_owned(),
        "shift" => "Shift".to_owned(),
        "enter" => "Enter".to_owned(),
        "space" => "Space".to_owned(),
        "escape" | "esc" => "Escape".to_owned(),
        _ if lower.len() > 1
            && lower.starts_with('f')
            && lower[1..].bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            lower.to_uppercase()
        }
        _ => lower,
    }
}

pub fn to_code_mirror_key_format(key: &str) -> String {
    let parts: Vec<&str> = if key.contains('+') {
        key.split('+').collect()
    } else {
        key.split('-').collect()
    };
    parts
        .iter()
        .map(|part| canonical_code_mirror(part))
        .collect::<Vec<_>>()
        .join("-")
}

pub fn format_mod_key(platform: &str) -> String {
    if platform == "macos" {
        "⌘".to_owned()
    } else {
        "Ctrl".to_owned()
    }
}

pub fn format_shortcut_for_display(key: &str, is_mac: bool) -> String {
    key.split(['-', '+'])
        .map(|part| {
            let lower = part.trim().to_lowercase();
            match lower.as_str() {
                "mod" if is_mac => "Cmd".to_owned(),
                "mod" | "ctrl" => "Ctrl".to_owned(),
                "alt" if is_mac => "Option".to_owned(),
                "alt" => "Alt".to_owned(),
                "shift" => "Shift".to_owned(),
                "enter" => "Enter".to_owned(),
                _ => lower.to_uppercase(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Match React's ASCII word boundaries for platform aliases. Keep other
/// words, punctuation and non-ASCII key names intact.
fn platform_words(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        let (word, suffix) = rest.split_at(end);
        out.push_str(
            if word.eq_ignore_ascii_case("cmd") || word.eq_ignore_ascii_case("command") {
                "Mod"
            } else if word.eq_ignore_ascii_case("option") {
                "Alt"
            } else {
                word
            },
        );
        let Some(separator) = suffix.chars().next() else {
            break;
        };
        out.push(separator);
        rest = &suffix[separator.len_utf8()..];
    }
    out
}

pub fn normalize_shortcut_input(key: &str) -> String {
    platform_words(key)
        .split(['-', '+'])
        .map(|part| part.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}'))
        .filter(|part| !part.is_empty())
        .map(|part| {
            let lower = part.to_ascii_lowercase();
            match lower.as_str() {
                "mod" => "Mod".to_owned(),
                "ctrl" => "Ctrl".to_owned(),
                "alt" => "Alt".to_owned(),
                "shift" => "Shift".to_owned(),
                "enter" => "Enter".to_owned(),
                "space" => "Space".to_owned(),
                "escape" | "esc" => "Escape".to_owned(),
                _ if lower.len() > 1
                    && lower.starts_with('f')
                    && lower[1..].bytes().all(|byte| byte.is_ascii_digit()) =>
                {
                    lower.to_ascii_uppercase()
                }
                _ => part.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests;
