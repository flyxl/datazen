//! The wapps management page's shared-summary derivations — the slice of
//! `windows/wapps/WappManagementPage.tsx`'s module scope that other wapps views
//! and the state share: the installed-wapp row, the API-version handshake, the
//! workspace/theme contribution predicates, and the filter/search/counts/
//! grouping derivations (the React file's `WappSummary` helpers, its
//! `PluginFilter` type and its three `useMemo`s, flattened to functions of the
//! state they derive from).
//!
//! React keeps the installed list in `stores/wappStore.ts` behind the host's
//! `list_wapps` command; the Rune store surface is [`AppState::wapps`]
//! (filled by `wapps_loaded` with the host's validated summary). This
//! module only derives the visible registry; it owns no state.

use crate::state_def::AppState;

use datazen_ui_api::types::wapp::WappSummary;
pub use datazen_ui_api::types::wapp::WAPP_API_VERSION;

/// React's `PluginFilter`: which contribution kind the page lists.
/// The content body defaults to Workspace (`useState(() =>
/// savedSnapshot?.filter ?? 'workspace')`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WappFilter {
    All,
    #[default]
    Workspace,
    Theme,
}

impl WappFilter {
    /// The three chips, in React's render order.
    pub const ALL: [Self; 3] = [Self::All, Self::Workspace, Self::Theme];

    /// The chip's key (`extension-filter-<f>`).
    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "extension-filter-all",
            Self::Workspace => "extension-filter-workspace",
            Self::Theme => "extension-filter-theme",
        }
    }

    /// The chip's i18n key (React's three-branch `t()` call).
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::All => "extensions.page.filterAll",
            Self::Workspace => "extensions.page.filterWorkspace",
            Self::Theme => "extensions.page.filterTheme",
        }
    }
}

/// Page actions and theme choices consume the validated manifest entries unchanged.
pub use datazen_ui_api::types::wapp::{
    WappPageSummary as WappPageSummaryVm, WappThemeSummary as WappThemeSummaryVm,
};

/// React's `hasPages` (`p.pages.length > 0`).
pub fn has_pages(wapp: &WappSummary) -> bool {
    !wapp.pages.is_empty()
}

/// React's `hasThemes` (`p.themes.length > 0`).
pub fn has_themes(wapp: &WappSummary) -> bool {
    !wapp.themes.is_empty()
}

/// React's `matchesFilter`.
pub fn matches_filter(wapp: &WappSummary, filter: WappFilter) -> bool {
    match filter {
        WappFilter::Workspace => has_pages(wapp),
        WappFilter::Theme => has_themes(wapp),
        WappFilter::All => true,
    }
}

/// Whether `wapp` matches the search text — React's
/// `p.name.toLowerCase().includes(q) || p.id... || (p.description ?? '')...`,
/// with the trimmed lowercase needle already prepared by the caller.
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

/// The page's `filtered` useMemo: the filter chip and the search box together
/// (`WappManagementPage.tsx:145-155`).
pub fn filtered_wapps(state: &AppState) -> Vec<&WappSummary> {
    let needle = state.wapp_search.text.trim().to_lowercase();
    state
        .wapps
        .iter()
        .filter(|wapp| matches_filter(wapp, state.wapp_filter) && matches_search(wapp, &needle))
        .collect()
}

/// The page's `counts` useMemo — over the whole installed list, not the
/// filtered one (`WappManagementPage.tsx:157-164`): the chips say how many of
/// each kind exist, whatever the search shows.
pub fn wapp_counts(wapps: &[WappSummary]) -> (usize, usize, usize) {
    (
        wapps.len(),
        wapps.iter().filter(|w| has_pages(w)).count(),
        wapps.iter().filter(|w| has_themes(w)).count(),
    )
}

/// The page's `allGroups` useMemo: the "all" view's two sections — the
/// workspace pages first, then the theme-only wapps (a wapp contributing both
/// kinds belongs to the Workspace group and shows exactly once). `None`
/// unless the filter is `all`, exactly as the memo's guard does.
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
