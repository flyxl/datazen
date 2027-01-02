
pub const DEFAULT_PANE_ID: &str = "main";

const PANE_SEPARATOR: &str = "::";

pub fn pane_key<'a>(panel_id: &str, pane_id: impl Into<Option<&'a str>>) -> String {
    match pane_id.into() {
        None | Some(DEFAULT_PANE_ID) => panel_id.to_owned(),
        Some(pane_id) => format!("{panel_id}{PANE_SEPARATOR}{pane_id}"),
    }
}

pub fn panel_id_of_pane_key(key: &str) -> &str {
    key.split_once(PANE_SEPARATOR)
        .map_or(key, |(panel, _)| panel)
}

pub fn pane_id_of_pane_key(key: &str) -> &str {
    key.split_once(PANE_SEPARATOR)
        .map_or(DEFAULT_PANE_ID, |(_, pane)| pane)
}

pub fn is_pane_key_of_panel(key: &str, panel_id: &str) -> bool {
    panel_id_of_pane_key(key) == panel_id
}

pub fn pane_keys_of_panel<'a>(
    keys: impl IntoIterator<Item = &'a str>,
    panel_id: &str,
) -> Vec<String> {
    keys.into_iter()
        .filter(|key| is_pane_key_of_panel(key, panel_id))
        .map(|key| key.to_owned())
        .collect()
}

pub fn pane_args<'a>(pane_id: Option<&'a str>) -> Vec<&'a str> {
    match pane_id {
        Some(pane_id) if pane_id != DEFAULT_PANE_ID => vec![pane_id],
        _ => Vec::new(),
    }
}

pub fn resolve_focused_pane_id(focused_pane_id: Option<&str>) -> &str {
    focused_pane_id.unwrap_or(DEFAULT_PANE_ID)
}
