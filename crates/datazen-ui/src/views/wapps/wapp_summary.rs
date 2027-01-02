
use crate::state_def::AppState;

use datazen_ui_api::types::wapp::WappSummary;
pub use datazen_ui_api::types::wapp::WAPP_API_VERSION;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WappFilter {
    All,
    #[default]
    Workspace,
    Theme,
}

impl WappFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Workspace, Self::Theme];

    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "extension-filter-all",
            Self::Workspace => "extension-filter-workspace",
            Self::Theme => "extension-filter-theme",
        }
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::All => "extensions.page.filterAll",
            Self::Workspace => "extensions.page.filterWorkspace",
            Self::Theme => "extensions.page.filterTheme",
        }
    }
}

pub use datazen_ui_api::types::wapp::{
    WappPageSummary as WappPageSummaryVm, WappThemeSummary as WappThemeSummaryVm,
};

pub fn has_pages(wapp: &WappSummary) -> bool {
    !wapp.pages.is_empty()
}

pub fn has_themes(wapp: &WappSummary) -> bool {
    !wapp.themes.is_empty()
}

pub fn matches_filter(wapp: &WappSummary, filter: WappFilter) -> bool {
    match filter {
        WappFilter::Workspace => has_pages(wapp),
        WappFilter::Theme => has_themes(wapp),
        WappFilter::All => true,
    }
}

fn matches_search(wapp: &WappSummary, needle: &str) -> bool {
    needle.is_empty()
        || wapp.name.to_lowercase().contains(needle)
        || wapp.id.to_lowercase().contains(needle)
        || wapp
            .description
            .as_deref()
            .unwrap_or_default()
            .to_lowercase()
            .contains(needle)
}

pub fn filtered_wapps(state: &AppState) -> Vec<&WappSummary> {
    let needle = state.wapp.wapp_search.text.trim().to_lowercase();
    state
        .wapp.wapps
        .iter()
        .filter(|wapp| matches_filter(wapp, state.wapp.wapp_filter) && matches_search(wapp, &needle))
        .collect()
}

pub fn wapp_counts(wapps: &[WappSummary]) -> (usize, usize, usize) {
    (
        wapps.len(),
        wapps.iter().filter(|w| has_pages(w)).count(),
        wapps.iter().filter(|w| has_themes(w)).count(),
    )
}

pub fn all_wapp_groups<'a>(
    filtered: &[&'a WappSummary],
    filter: WappFilter,
) -> Option<[(&'static str, Vec<&'a WappSummary>); 2]> {
    if filter != WappFilter::All {
        return None;
    }
    Some([
        (
            "workspace",
            filtered.iter().copied().filter(|w| has_pages(w)).collect(),
        ),
        (
            "theme",
            filtered
                .iter()
                .copied()
                .filter(|w| !has_pages(w) && has_themes(w))
                .collect(),
        ),
    ])
}
