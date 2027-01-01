use super::ids::{parse_wapp_theme_pack_id, THEME_PACK_CHANGED_EVENT};

pub const THEME_PACK_APPLY_GAP: [&str; 8] = [
    "style element injection by id",
    "getComputedStyle background sync",
    "URL.createObjectURL / revokeObjectURL",
    "wappCommands.readWappFile / getWappManifest",
    "setActiveIconResolver / bootstrapDefaultIconResolver",
    "setPackEditorColorOverlay / setChartPaletteOverride",
    "window.chrome.setBackgroundRootColor",
    "emitCrossWindow",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemePackSelection {
    Wapp { wapp_id: String, theme_id: String },
    None,
    Unknown(String),
}

pub fn classify_theme_pack(pack_id: Option<&str>) -> ThemePackSelection {
    match pack_id {
        None => ThemePackSelection::None,
        Some(pack_id) => match parse_wapp_theme_pack_id(Some(pack_id)) {
            Some((wapp_id, theme_id)) => ThemePackSelection::Wapp { wapp_id, theme_id },
            None => ThemePackSelection::Unknown(pack_id.to_owned()),
        },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemePackApplyResult {
    Ok,
    Err(String),
}

/// A validated, enabled Wapp theme contribution read by a native host.
/// `tokens_css` remains data: the Rune adapter only parses supported semantic
/// colour tokens and never evaluates CSS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeThemePack {
    pub pack_id: String,
    pub modes: Vec<String>,
    pub tokens_css: String,
}

pub fn unknown_theme_pack_error(pack_id: &str) -> String {
    format!("unknown theme pack: {pack_id}")
}

pub fn invalid_wapp_theme_id_error(pack_id: &str) -> String {
    format!("invalid wapp theme id: {pack_id}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemePackApplyPlan {
    pub selection: ThemePackSelection,
    pub reset: bool,
    pub sync_background: bool,
    pub notify: bool,
    pub broadcast_payload: Option<Option<String>>,
    pub result: ThemePackApplyResult,
}

pub fn plan_theme_pack_apply(
    pack_id: Option<&str>,
    broadcast: bool,
    wapp_error: Option<String>,
) -> ThemePackApplyPlan {
    let selection = classify_theme_pack(pack_id);
    match selection.clone() {
        ThemePackSelection::Wapp { .. } => {
            let pack_id = pack_id.unwrap_or("");
            let (result, payload) = match wapp_error {
                None => (ThemePackApplyResult::Ok, Some(pack_id.to_owned())),
                Some(message) => (ThemePackApplyResult::Err(message), None),
            };
            ThemePackApplyPlan {
                selection,
                reset: true,
                sync_background: true,
                notify: true,
                broadcast_payload: if broadcast { Some(payload) } else { None },
                result,
            }
        }
        ThemePackSelection::None => ThemePackApplyPlan {
            selection,
            reset: true,
            sync_background: true,
            notify: true,
            broadcast_payload: if broadcast { Some(None) } else { None },
            result: ThemePackApplyResult::Ok,
        },
        ThemePackSelection::Unknown(unknown) => ThemePackApplyPlan {
            selection,
            reset: true,
            sync_background: false,
            notify: false,
            broadcast_payload: None,
            result: ThemePackApplyResult::Err(unknown_theme_pack_error(&unknown)),
        },
    }
}

#[cfg(test)]
mod tests;
