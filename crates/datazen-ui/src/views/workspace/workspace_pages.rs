
use std::rc::Rc;

use crate::views::wapp_page_shell::WorkspaceTabVm;
use crate::views::workspace_navigator::WorkspacePageEntry;
use crate::views::WappPageSummaryVm;
use datazen_ui_api::types::wapp::WappSummary;

pub const WAPPS_OPEN_PAGE_EVENT: &str = "wapps:open-page";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenPageEventPayload {
    pub wapp_id: Option<String>,
    pub page_id: Option<String>,
}

pub use crate::workspace_tabs_store::workspace_tab_key;

fn page_title<'a>(wapp: &'a WappSummary, page: &'a WappPageSummaryVm) -> &'a str {
    if page.title.is_empty() {
        wapp.name.as_str()
    } else {
        page.title.as_str()
    }
}

fn to_entry<'a>(wapp: &'a WappSummary, page: &'a WappPageSummaryVm) -> WorkspacePageEntry<'a> {
    WorkspacePageEntry {
        key: workspace_tab_key(&wapp.id, &page.id),
        wapp_id: &wapp.id,
        page_id: &page.id,
        title: page_title(wapp, page),
        icon: page.icon.as_deref(),
        version: &wapp.version,
        author: wapp.author.as_deref(),
        description: wapp.description.as_deref(),
    }
}

pub fn derive_workspace_pages(wapps: &[WappSummary]) -> Vec<WorkspacePageEntry<'_>> {
    wapps
        .iter()
        .filter(|wapp| wapp.enabled && !wapp.pages.is_empty())
        .flat_map(|wapp| wapp.pages.iter().map(|page| to_entry(wapp, page)))
        .collect()
}

pub fn build_workspace_tab(wapp: &WappSummary, page: &WappPageSummaryVm) -> WorkspaceTabVm {
    WorkspaceTabVm::with_key(
        wapp.id.as_str(),
        page.id.as_str(),
        page_title(wapp, page),
        page.icon.clone(),
        wapp.version.as_str(),
    )
}

pub type OpenWorkspaceTabSlot<S> = Rc<dyn Fn(&mut S, WorkspaceTabVm)>;

pub fn open_wapp_page<S: 'static>(
    wapps: &[WappSummary],
    wapp_id: &str,
    page_id: Option<&str>,
    open: &OpenWorkspaceTabSlot<S>,
    host: &mut S,
) -> bool {
    let Some(tab) = resolve_wapp_tab(wapps, wapp_id, page_id) else {
        return false;
    };
    open(host, tab);
    true
}

pub(crate) fn resolve_wapp_tab(
    wapps: &[WappSummary],
    wapp_id: &str,
    page_id: Option<&str>,
) -> Option<WorkspaceTabVm> {
    let wapp = wapps.iter().find(|wapp| wapp.id == wapp_id)?;
    if !wapp.enabled {
        return None;
    }
    let page = match page_id.filter(|id| !id.is_empty()) {
        Some(page_id) => wapp.pages.iter().find(|page| page.id == page_id),
        None => wapp.pages.first(),
    }?;
    Some(build_workspace_tab(wapp, page))
}
