//! Port of `packages/frontend/src/windows/workspace/workspacePages.ts` (T224).
//!
//! The workspace mode's pages derivation: the flattened "enabled wapp ×
//! contributed page" rows the navigator rail, the default card grid and the
//! deep-link resolve all share, plus the module-level pieces around it — the
//! `wapps:open-page` event name and payload, the workspace tab key builder,
//! and the resolve-then-open `openWappPage` entry point. The React file is
//! pure derivation over the wapp store's list (Rune: the `wapps` slice
//! `AppState` already carries, filled by the `wapps_state.rs` seam), so the
//! port is free functions the host calls — no state, no effects.
//!
//! ## What maps where
//!
//! | React | Rune |
//! |---|---|
//! | `WAPPS_OPEN_PAGE_EVENT` | [`WAPPS_OPEN_PAGE_EVENT`] — same literal, mirroring `crates/datazen/src/wapps/protocol.rs` |
//! | `OpenPageEventPayload` (`wappId?`, `pageId?`, `params?`) | [`OpenPageEventPayload`] — re-homed from the T200 port's mirror (the deep-link body's parameter); `params` is ignored by the React file itself (the F6 bridge consumer stores it with the tab) and is deliberately not carried |
//! | `WorkspacePageEntry` | the T145 mirror in `workspace_navigator.rs` — reused unchanged; the shape fits the derivation exactly |
//! | `workspaceTabKey` (imported from `stores/workspaceTabsStore.ts`) | [`workspace_tab_key`] — the store's own port (T143/T172 area) should reuse this, not re-spell the form |
//! | `toEntry` (private) | [`to_entry`] (private) |
//! | `deriveWorkspacePages` | [`derive_workspace_pages`] |
//! | `useWorkspacePages` (the memoized store read) | the host's call of [`derive_workspace_pages`] over `&state.wapps` per build — the `useMemo` disappears in immediate mode |
//! | `buildWorkspaceTab` | [`build_workspace_tab`] → the T067 `WorkspaceTabVm` (`wapp_page_shell.rs`) |
//! | `openWappPage` (resolve + `useWorkspaceTabsStore.getState().open(tab)`) | [`open_wapp_page`] — the wapp-store read is the `wapps` slice parameter; the tabs store's `open` action is the [`OpenWorkspaceTabSlot`] host seam (the store port is ahead, so the host wires it) |
//!
//! ## Derivation rules (the contract the tests pin)
//!
//! - only enabled wapps contribute, and only when they contribute at least
//!   one page (`p.enabled && p.pages.length > 0`);
//! - rows keep install order — the wapp list's order, each wapp's pages in
//!   their contribution order (React's `filter` + `flatMap`);
//! - `title` is `page.title || wapp.name` — truthiness, so an *empty* page
//!   title falls back to the wapp's name while a whitespace title survives;
//! - `key` is `workspaceTabKey(wapp.id, page.id)` = `${wappId}:${pageId}`;
//!   `icon` is the page's own optional icon (never the wapp package icon);
//!   `version`/`author`/`description` are the wapp's;
//! - `openWappPage`'s resolve gates: `false` for a missing wapp, a disabled
//!   wapp, a wapp with no pages, or a `pageId` no page matches — and a
//!   *falsy* `pageId` (`undefined` or the empty string) opens the wapp's
//!   first page.

use std::rc::Rc;

use crate::views::wapp_page_shell::WorkspaceTabVm;
use crate::views::workspace_navigator::WorkspacePageEntry;
use crate::views::WappPageSummaryVm;
use datazen_ui_api::types::wapp::WappSummary;

/// Mirrors `WAPPS_OPEN_PAGE_EVENT` in `crates/datazen/src/wapps/protocol.rs`:
/// the event the host emits when a `datazen://…/open?page=…` deep link
/// resolves to a contributed page. Payload: `{ wappId, pageId, params }`.
pub const WAPPS_OPEN_PAGE_EVENT: &str = "wapps:open-page";

/// React's `OpenPageEventPayload` (`windows/workspace/workspacePages.ts`):
/// the raw `wapps:open-page` deep-link event — no Tauri envelope, the
/// EventChannel rail delivers the bare object. `params` (startup params the
/// bridge forwards to the wapp page) is ignored by the React file itself and
/// rides the F6 bridge consumer, so it is deliberately not carried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenPageEventPayload {
    pub wapp_id: Option<String>,
    pub page_id: Option<String>,
}

/// React's `workspaceTabKey` (`stores/workspaceTabsStore.ts`): the stable
/// `${wappId}:${pageId}` key an open tab and its entry share. Declared here
/// because that is the file that spells it; the workspace-tabs store's own
/// port (T143/T172 area) should reuse this instead of re-spelling the form.
pub fn workspace_tab_key(wapp_id: &str, page_id: &str) -> String {
    format!("{wapp_id}:{page_id}")
}

/// React's `toEntry`: one flattened row from an enabled wapp and one of its
/// contributed pages. `title: page.title || wapp.name` — truthiness, so an
/// empty page title falls back to the wapp's name.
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

/// React's `deriveWorkspacePages`: all pages contributed by enabled wapps,
/// in install order — the wapp list's order, each wapp's pages in their
/// contribution order. This is the body `useWorkspacePages` memoizes; the
/// host calls it over its wapps slice whenever it builds the workspace.
pub fn derive_workspace_pages(wapps: &[WappSummary]) -> Vec<WorkspacePageEntry> {
    wapps
        .iter()
        .filter(|wapp| wapp.enabled && !wapp.pages.is_empty())
        .flat_map(|wapp| wapp.pages.iter().map(|page| to_entry(wapp, page)))
        .collect()
}

/// React's `buildWorkspaceTab`: the workspace tab a resolved page opens —
/// the entry's fields minus `author`/`description` (the tab carries
/// neither), i.e. the T067 `WorkspaceTabVm` payload.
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
        // The page contribution's own icon, not the package icon.
        icon: page.icon.clone(),
        version: wapp.version.clone(),
    }
}

/// The workspace-tabs store's `open(tab)` — the host seam the resolve hands
/// its built tab to (React: `useWorkspaceTabsStore.getState().open(tab)`).
pub type OpenWorkspaceTabSlot<S> = Rc<dyn Fn(&mut S, WorkspaceTabVm)>;

/// React's `openWappPage`: resolve + open a workspace app page tab
/// (activating it — the store's `open` is idempotent per key). Returns
/// `false` when the wapp is missing/disabled or has no such page — callers
/// decide whether to surface that to the user. The wapp-store read is the
/// `wapps` slice parameter; the tabs-store write is the [`OpenWorkspaceTabSlot`].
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

/// Resolve only the authorized page's tab metadata while borrowing the live
/// registry; a caller can then release the read before writing the tab store.
pub(crate) fn resolve_wapp_tab(
    wapps: &[WappSummary],
    wapp_id: &str,
    page_id: Option<&str>,
) -> Option<WorkspaceTabVm> {
    let wapp = wapps.iter().find(|wapp| wapp.id == wapp_id)?;
    if !wapp.enabled {
        return None;
    }
    // React treats undefined or empty pageId as the first contributed page.
    let page = match page_id.filter(|id| !id.is_empty()) {
        Some(page_id) => wapp.pages.iter().find(|page| page.id == page_id),
        None => wapp.pages.first(),
    }?;
    Some(build_workspace_tab(wapp, page))
}
