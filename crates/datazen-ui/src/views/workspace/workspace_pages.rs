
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

pub fn workspace_tab_key(wapp_id: &str, page_id: &str) -> String {
    format!("{wapp_id}:{page_id}")
}

fn to_entry(wapp: &WappSummary, page: &WappPageSummaryVm) -> WorkspacePageEntry {
    let tab = build_workspace_tab(wapp, page);
    WorkspacePageEntry {
        key: tab.key,
        wapp_id: tab.wapp_id,
        page_id: tab.page_id,
        title: tab.title,
        icon: tab.icon,
        version: tab.version,
        author: wapp.author.clone(),
        description: wapp.description.clone(),
    }
}

pub fn derive_workspace_pages(wapps: &[WappSummary]) -> Vec<WorkspacePageEntry> {
    wapps
        .iter()
        .filter(|wapp| wapp.enabled && !wapp.pages.is_empty())
        .flat_map(|wapp| wapp.pages.iter().map(|page| to_entry(wapp, page)))
        .collect()
}

pub fn build_workspace_tab(wapp: &WappSummary, page: &WappPageSummaryVm) -> WorkspaceTabVm {
    WorkspaceTabVm {
        key: workspace_tab_key(&wapp.id, &page.id),
        wapp_id: wapp.id.clone(),
        page_id: page.id.clone(),
        title: if page.title.is_empty() {
            wapp.name.clone()
        } else {
            page.title.clone()
        },
        icon: page.icon.clone(),
        version: wapp.version.clone(),
    }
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
