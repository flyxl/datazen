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
mod tests {
    use super::*;

    fn custom(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn action_and_preset_literals() {
        for (action, literal) in [
            (KeymapAction::Execute, "execute"),
            (KeymapAction::ExecuteAll, "executeAll"),
            (KeymapAction::NewQuery, "newQuery"),
            (KeymapAction::CloseTab, "closeTab"),
            (KeymapAction::SaveQuery, "saveQuery"),
            (KeymapAction::FormatSql, "formatSql"),
        ] {
            assert_eq!(action.as_str(), literal);
        }
        assert_eq!(KeymapPreset::Default.as_str(), "default");
        assert_eq!(KeymapPreset::parse("dbeaver"), Some(KeymapPreset::Dbeaver));
        assert_eq!(KeymapPreset::parse("unknown"), None);
    }

    #[test]
    fn the_catalog_and_all_three_presets_are_exact() {
        assert_eq!(KEYMAP_ACTIONS.len(), 6);
        assert_eq!(
            KEYMAP_ACTIONS[0],
            (KeymapAction::Execute, "keymap.action.execute")
        );
        assert_eq!(KEYMAP_PRESETS.len(), 3);
        assert_eq!(
            get_action_shortcut(KeymapAction::ExecuteAll, "default", &BTreeMap::new()),
            "Mod-Shift-Enter"
        );
        assert_eq!(
            get_action_shortcut(KeymapAction::ExecuteAll, "dbeaver", &BTreeMap::new()),
            "Alt-x"
        );
        assert_eq!(
            get_action_shortcut(KeymapAction::NewQuery, "dbeaver", &BTreeMap::new()),
            "Ctrl-]"
        );
        assert_eq!(
            get_action_shortcut(KeymapAction::Execute, "navicat", &BTreeMap::new()),
            "Mod-r"
        );
        assert_eq!(
            get_action_shortcut(KeymapAction::FormatSql, "navicat", &BTreeMap::new()),
            "Mod-Shift-f"
        );
    }

    #[test]
    fn custom_shortcuts_win_and_empty_custom_falls_back() {
        let overrides = custom(&[("execute", "F5")]);
        assert_eq!(
            get_action_shortcut(KeymapAction::Execute, "navicat", &overrides),
            "F5"
        );
        let empty = custom(&[("execute", "")]);
        assert_eq!(
            get_action_shortcut(KeymapAction::Execute, "navicat", &empty),
            "Mod-r"
        );
    }

    #[test]
    fn native_snapshot_resolves_preset_and_custom_bindings() {
        let mut settings = NativeKeymapSettings {
            preset: KeymapPreset::Navicat,
            custom: custom(&[("saveQuery", "Alt-s")]),
        };

        assert_eq!(settings.binding(KeymapAction::Execute), "Mod-r");
        assert_eq!(settings.binding(KeymapAction::SaveQuery), "Alt-s");

        settings.preset = KeymapPreset::Dbeaver;
        assert_eq!(settings.binding(KeymapAction::ExecuteAll), "Alt-x");
        assert_eq!(
            NativeKeymapSettings::default().preset,
            KeymapPreset::Default
        );
    }

    #[test]
    fn unknown_preset_falls_back_to_default() {
        assert_eq!(
            get_action_shortcut(KeymapAction::Execute, "mystery", &BTreeMap::new()),
            "Mod-Enter"
        );
    }

    #[test]
    fn hook_and_code_mirror_formats() {
        assert_eq!(to_shortcut_hook_format("Mod-Shift-F12"), "mod+shift+f12");
        assert_eq!(to_code_mirror_key_format("mod+enter"), "Mod-Enter");
        assert_eq!(to_code_mirror_key_format("Ctrl-Shift-F"), "Ctrl-Shift-f");
        assert_eq!(to_code_mirror_key_format("esc"), "Escape");
        assert_eq!(to_code_mirror_key_format("f2"), "F2");
        assert_eq!(to_code_mirror_key_format("space"), "Space");
    }

    #[test]
    fn mod_key_symbol_follows_the_platform() {
        assert_eq!(format_mod_key("macos"), "⌘");
        assert_eq!(format_mod_key("windows"), "Ctrl");
        assert_eq!(format_mod_key("unknown"), "Ctrl");
    }

    #[test]
    fn display_format_is_injected_with_the_platform() {
        assert_eq!(
            format_shortcut_for_display("Mod-Alt-Enter", true),
            "Cmd+Option+Enter"
        );
        assert_eq!(
            format_shortcut_for_display("mod+alt+enter", false),
            "Ctrl+Alt+Enter"
        );
        assert_eq!(format_shortcut_for_display("shift+F3", false), "Shift+F3");
    }

    #[test]
    fn shortcut_input_keeps_key_spelling_and_handles_platform_word_boundaries() {
        for (input, expected) in [
            ("  cmd  +   shift -   x ", "Mod-Shift-x"),
            ("Ctrl+   É", "Ctrl-É"),
            ("3cmd+f03", "3cmd-F03"),
            ("cmd_x+option", "cmd_x-Alt"),
            ("cmd中文+esc", "Mod中文-Escape"),
            ("option+ +enter", "Alt-Enter"),
        ] {
            assert_eq!(normalize_shortcut_input(input), expected);
        }
    }

    #[test]
    fn shortcut_input_normalizes_platform_words_and_separators() {
        assert_eq!(
            normalize_shortcut_input(" Cmd + Shift - Enter "),
            "Mod-Shift-Enter"
        );
        assert_eq!(normalize_shortcut_input("Cmd + Option + F2"), "Mod-Alt-F2");
        assert_eq!(normalize_shortcut_input("esc"), "Escape");
        assert_eq!(normalize_shortcut_input("custom-pAst"), "custom-pAst");
    }
}
