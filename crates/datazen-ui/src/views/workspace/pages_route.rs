use crate::ui::layout::Flexible;
use std::{collections::BTreeSet, rc::Rc};

use datazen_ui_api::WappListError;
use rune::{col, El, Tx};

use crate::{
    constants::{
        WORKSPACE_SIDEBAR_WIDTH_DEFAULT, WORKSPACE_SIDEBAR_WIDTH_KEY, WORKSPACE_SIDEBAR_WIDTH_MAX,
        WORKSPACE_SIDEBAR_WIDTH_MIN,
    },
    i18n::t,
    splitter::{splitter_handle, splitter_size, SplitAxis},
    AppState, Section,
};

use super::{
    wapp_page_shell::WappPageShellState,
    workspace_pages::derive_workspace_pages,
    workspace_view::WorkspaceView,
};

pub(super) fn view(state: &AppState, dark: bool) -> El {
    let pages = derive_workspace_pages(&state.wapp.wapps);
    let tabs = &state.wapp.workspace_tabs.tabs;
    let active_key = state.wapp.workspace_tabs.active_key.as_deref();
    let width = splitter_size(
        state,
        WORKSPACE_SIDEBAR_WIDTH_KEY,
        WORKSPACE_SIDEBAR_WIDTH_DEFAULT,
    );
    let resize = splitter_handle(
        state,
        WORKSPACE_SIDEBAR_WIDTH_KEY,
        SplitAxis::Vertical,
        WORKSPACE_SIDEBAR_WIDTH_MIN,
        WORKSPACE_SIDEBAR_WIDTH_MAX,
        WORKSPACE_SIDEBAR_WIDTH_DEFAULT,
    );
    let native_surface_suppressed = state.wapp.wapp_session_approval.is_some();
    let mut workspace =
        WorkspaceView::<AppState>::new(&pages, tabs, &state.wapp.workspace_shell_states, active_key)
            .sidebar_width(width as f32)
            .resize_handle(resize)
            .on_open_extensions(Rc::new(|state| state.select(Section::Wapps)))
            .on_open_page(Rc::new(|state, wapp_id, page_id| {
                state.open_wapp_page_at(wapp_id, Some(page_id));
            }))
            .on_activate_tab(Rc::new(|state, key| state.wapp.workspace_tabs.activate(key)))
            .on_close_tab(Rc::new(|state, key| {
                state.wapp.workspace_tabs.close(key);
                state.wapp.workspace_shell_states.remove(key);
            }))
            .shell_lens(Rc::new(|state, key| {
                state
                    .wapp.workspace_shell_states
                    .entry(key.to_owned())
                    .or_default()
            }));
    if let Some(host) = state.wapp.wapp_page_surface_host.clone() {
        workspace = workspace.surface(Rc::new(move |tab, src, active, reload_nonce| {
            host.surface(tab, src, active && !native_surface_suppressed, reload_nonce)
        }));
    }
    let workspace = workspace.main_window(dark);

    let status = match state.wapp.wapps_list_problem {
        Some(WappListError::Unavailable) => Some(t("extensions.page.nativeListUnavailable")),
        Some(WappListError::Unreadable) => Some(t("extensions.page.nativeListUnreadable")),
        None if !pages.is_empty() && state.wapp.wapp_page_surface_host.is_none() => {
            Some(t("workspace.nativeReadOnly"))
        }
        None if state.wapp.wapps_pending.is_some() => Some(t("extensions.page.nativeRefreshing")),
        None => None,
    };
    let Some(status) = status else {
        return workspace;
    };
    let theme = crate::ui::theme::app_theme(dark);
    col()
        .w_full()
        .h_full()
        .child(
            crate::ui::typography::secondary_label(theme, status)
                .key("workspace-pages-status")
                .padding(8.0)
                .w_full()
                .wrap(),
        )
        .child(col().w_full().flex_height().child(workspace))
}

pub(super) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(host) = state.wapp.wapp_page_surface_host.clone() else {
        return false;
    };

    let mut dirty = false;
    let tabs = &state.wapp.workspace_tabs.tabs;
    let keys = tabs
        .iter()
        .map(|tab| tab.key.as_str())
        .collect::<BTreeSet<_>>();
    for tab in tabs {
        let active = state.wapp.workspace_tabs.active_key.as_deref() == Some(tab.key.as_str());
        let mut shell = state
            .wapp.workspace_shell_states
            .remove(&tab.key)
            .unwrap_or_else(|| {
                WappPageShellState::new(tab, active, &state.wapp.workspace_entry_cache, tx)
            });
        shell.sync_activation(active);
        shell.sync_icon(tab.icon.as_deref());

        if shell.begin_resolve(tab, None, &mut state.wapp.workspace_entry_cache, tx)
            == super::wapp_page_shell::ResolveStart::FetchManifest
        {
            let manifest = host.resolve_entry(&tab.wapp_id);
            shell.resolve_answer(
                tab,
                manifest
                    .as_ref()
                    .map(|(version, entry)| (version.as_str(), entry.as_str())),
                &mut state.wapp.workspace_entry_cache,
                tx,
            );
            dirty = true;
        }
        dirty |= shell.tick(tx.clock());
        state.wapp.workspace_shell_states.insert(tab.key.clone(), shell);
    }
    let previous = state.wapp.workspace_shell_states.len();
    state
        .wapp.workspace_shell_states
        .retain(|key, _| keys.contains(key.as_str()));
    dirty |= state.wapp.workspace_shell_states.len() != previous;

    if state.wapp.wapps_loaded {
        let tab_count = state.wapp.workspace_tabs.tabs.len();
        let gone = WorkspaceView::<AppState>::gone_wapp_ids(&state.wapp.wapps, true, tabs)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for wapp_id in gone {
            let keys = state
                .wapp.workspace_tabs
                .tabs
                .iter()
                .filter(|tab| tab.wapp_id == wapp_id)
                .map(|tab| tab.key.clone())
                .collect::<Vec<_>>();
            state.wapp.workspace_tabs.close_by_wapp(&wapp_id);
            for key in keys {
                state.wapp.workspace_shell_states.remove(&key);
            }
        }
        dirty |= state.wapp.workspace_tabs.tabs.len() != tab_count;
    }

    let stale_approval = state.wapp.wapp_session_approval.as_ref().is_some_and(|request| {
        !state
            .wapp.workspace_tabs
            .tabs
            .iter()
            .any(|tab| tab.key == request.tab_key && tab.wapp_id == request.wapp_id)
            || !state
                .wapp.workspace_shell_states
                .get(&request.tab_key)
                .is_some_and(|shell| shell.reload_nonce() == request.reload_nonce)
    });
    if stale_approval {
        if let Some(request) = state.wapp.wapp_session_approval.take() {
            let _ = host.respond_session_approval(
                &request.request_id,
                &request.tab_key,
                &request.wapp_id,
                request.reload_nonce,
                false,
            );
        }
        dirty = true;
    }

    let active_key = (state.active == Section::WorkspacePages
        && state.wapp.wapp_session_approval.is_none())
    .then_some(state.wapp.workspace_tabs.active_key.as_deref())
    .flatten();
    host.reconcile(&state.wapp.workspace_tabs.tabs, active_key);
    if host.restore_pending_page_focus() {
        tx.wake_after(std::time::Duration::from_millis(120));
    }
    host.update_bridge_context(
        state.connection.desktop_connection.clone(),
        state.builtin_language().code().to_owned(),
        state.dark_theme(),
    );
    for event in host.take_events() {
        let (tab_key, reload_nonce, loaded) = match event {
            super::wapp_page_host::WappPageSurfaceEvent::Loaded {
                tab_key,
                wapp_id: _,
                reload_nonce,
            } => (tab_key, reload_nonce, true),
            super::wapp_page_host::WappPageSurfaceEvent::Failed {
                tab_key,
                reload_nonce,
            } => (tab_key, reload_nonce, false),
            super::wapp_page_host::WappPageSurfaceEvent::OpenPage { wapp_id, page_id } => {
                dirty |= state.open_wapp_page_at(&wapp_id, Some(&page_id));
                continue;
            }
            super::wapp_page_host::WappPageSurfaceEvent::BridgeMessage { .. } => {
                continue;
            }
            super::wapp_page_host::WappPageSurfaceEvent::BridgeResponse {
                tab_key,
                reload_nonce,
                message,
            } => {
                host.post_message(&tab_key, reload_nonce, &message);
                continue;
            }
            super::wapp_page_host::WappPageSurfaceEvent::BridgeNotification { title, body } => {
                state
                    .shell.shell_feedback
                    .dashboard_notification(title, body.unwrap_or_default());
                dirty = true;
                continue;
            }
            super::wapp_page_host::WappPageSurfaceEvent::SessionApprovalRequired {
                request_id,
                tab_key,
                wapp_id,
                reload_nonce,
                connection_id,
                database,
                schema,
            } => {
                let current_page = state
                    .wapp.workspace_shell_states
                    .get(&tab_key)
                    .is_some_and(|shell| shell.reload_nonce() == reload_nonce)
                    && state
                        .wapp.workspace_tabs
                        .tabs
                        .iter()
                        .any(|tab| tab.key == tab_key && tab.wapp_id == wapp_id);
                if current_page && state.wapp.wapp_session_approval.is_none() {
                    host.focus_modal_parent(&tab_key, reload_nonce);
                    state.wapp.wapp_session_approval =
                        Some(super::wapp_page_host::WappSessionApprovalRequest {
                            request_id,
                            tab_key,
                            wapp_id,
                            reload_nonce,
                            connection_id,
                            database,
                            schema,
                        });
                    state.wapp.wapp_session_approval_epoch =
                        state.wapp.wapp_session_approval_epoch.wrapping_add(1);
                } else {
                    let _ = host.respond_session_approval(
                        &request_id,
                        &tab_key,
                        &wapp_id,
                        reload_nonce,
                        false,
                    );
                }
                dirty = true;
                continue;
            }
        };
        let Some(shell) = state.wapp.workspace_shell_states.get_mut(&tab_key) else {
            continue;
        };
        if shell.reload_nonce() != reload_nonce {
            continue;
        }
        if loaded {
            shell.on_load();
        } else {
            shell.on_error();
        }
        dirty = true;
    }
    dirty
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    use crate::{
        views::{wapp_page_shell::WorkspaceTabVm, WappPageSummaryVm},
        workspace_tabs_store::WorkspaceTab,
    };
    use datazen_ui_api::types::wapp::WappSummary;
    use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage};
    use rune::Tx;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct SurfaceCall {
        key: String,
        src: String,
        active: bool,
        reload_nonce: u32,
    }

    #[derive(Default)]
    struct HostProbe {
        surfaces: RefCell<Vec<SurfaceCall>>,
        reconciles: RefCell<Vec<(Vec<String>, Option<String>)>>,
        reconciled_tabs_ptr: Cell<usize>,
        surfaced_tab_ptr: Cell<usize>,
        events: RefCell<Vec<super::super::wapp_page_host::WappPageSurfaceEvent>>,
        session_responses: RefCell<Vec<(String, String, String, u32, bool)>>,
        modal_parent_focus: RefCell<Vec<(String, u32)>>,
        focus_restores: RefCell<usize>,
    }

    impl super::super::wapp_page_host::WappPageSurfaceHost for HostProbe {
        fn resolve_entry(&self, wapp_id: &str) -> Option<(String, String)> {
            (wapp_id == "acme.audit").then(|| ("1.0.0".into(), "index.html".into()))
        }

        fn reconcile(&self, tabs: &[WorkspaceTabVm], active_key: Option<&str>) {
            self.reconciled_tabs_ptr.set(tabs.as_ptr() as usize);
            self.reconciles.borrow_mut().push((
                tabs.iter().map(|tab| tab.key.clone()).collect(),
                active_key.map(str::to_owned),
            ));
        }

        fn surface(
            &self,
            tab: &WorkspaceTabVm,
            src: &str,
            active: bool,
            reload_nonce: u32,
        ) -> Option<El> {
            self.surfaced_tab_ptr
                .set(tab as *const WorkspaceTabVm as usize);
            self.surfaces.borrow_mut().push(SurfaceCall {
                key: tab.key.clone(),
                src: src.to_owned(),
                active,
                reload_nonce,
            });
            Some(rune::el().key(format!("test-wapp-surface-{}", tab.key)))
        }

        fn focus_modal_parent(&self, tab_key: &str, reload_nonce: u32) {
            self.modal_parent_focus
                .borrow_mut()
                .push((tab_key.to_owned(), reload_nonce));
        }

        fn take_events(&self) -> Vec<super::super::wapp_page_host::WappPageSurfaceEvent> {
            std::mem::take(&mut *self.events.borrow_mut())
        }

        fn post_message(&self, _tab_key: &str, _reload_nonce: u32, _message: &serde_json::Value) {}

        fn respond_session_approval(
            &self,
            request_id: &str,
            tab_key: &str,
            wapp_id: &str,
            reload_nonce: u32,
            approved: bool,
        ) -> bool {
            self.session_responses.borrow_mut().push((
                request_id.to_owned(),
                tab_key.to_owned(),
                wapp_id.to_owned(),
                reload_nonce,
                approved,
            ));
            true
        }

        fn update_bridge_context(
            &self,
            _active_connection_id: Option<String>,
            _locale: String,
            _dark: bool,
        ) {
        }

        fn restore_pending_page_focus(&self) -> bool {
            *self.focus_restores.borrow_mut() += 1;
            false
        }
    }

    struct PageAdapter {
        supports_list: bool,
        supports_pages: bool,
    }

    datazen_ui_api::default_desktop_ports!(PageAdapter, except ExtensionPort);

    impl datazen_ui_api::ports::ConnectionPort for PageAdapter {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::ExtensionPort for PageAdapter {
        fn supports_wapp_list(&self) -> bool {
            self.supports_list
        }

        fn supports_wapp_pages(&self) -> bool {
            self.supports_pages
        }
    }

    impl datazen_ui_api::ports::TablePort for PageAdapter {
        fn read_table_page(
            &mut self,
            _table: &str,
            _page: u32,
            _page_size: u32,
            _sort: Option<&ColumnSort>,
            _filter: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
        }

        fn commit_cells(
            &mut self,
            _table: &str,
            _edits: &[(u32, String, String)],
        ) -> Result<u32, String> {
            Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
        }
    }

    impl DesktopAdapter for PageAdapter {}

    fn installed_wapp() -> WappSummary {
        WappSummary {
            id: "acme.audit".into(),
            name: "Audit".into(),
            version: "1.0.0".into(),
            api_version: crate::views::WAPP_API_VERSION,
            author: Some("Acme".into()),
            description: None,
            icon: None,
            enabled: true,
            permissions: Vec::new(),
            pages: vec![
                WappPageSummaryVm {
                    id: "overview".into(),
                    title: "Overview".into(),
                    icon: None,
                },
                WappPageSummaryVm {
                    id: "history".into(),
                    title: "History".into(),
                    icon: None,
                },
            ],
            themes: Vec::new(),
            ai_tools: None,
        }
    }

    #[test]
    fn production_route_opens_deep_links_preserves_tab_surfaces_and_cleans_them_up() {
        let host = Rc::new(HostProbe::default());
        let mut state = AppState::default();
        state.desktop = Box::new(PageAdapter {
            supports_list: true,
            supports_pages: true,
        });
        state.wapp.wapp_page_surface_host = Some(host.clone());
        state.wapp.wapps = vec![installed_wapp()];
        state.wapp.wapps_loaded = true;

        assert!(state.open_wapp_page_at("acme.audit", Some("overview")));
        assert!(poll(&mut state, &mut Tx::default()));
        assert_eq!(
            host.reconciles.borrow().last(),
            Some(&(
                vec!["acme.audit:overview".into()],
                Some("acme.audit:overview".into())
            ))
        );

        assert_eq!(
            host.reconciled_tabs_ptr.get(),
            state.wapp.workspace_tabs.tabs.as_ptr() as usize
        );
        let _workspace = view(&state, false);
        assert_eq!(
            host.surfaced_tab_ptr.get(),
            &state.wapp.workspace_tabs.tabs[0] as *const WorkspaceTab as usize
        );
        assert_eq!(
            host.surfaces.borrow().as_slice(),
            &[SurfaceCall {
                key: "acme.audit:overview".into(),
                src: "datazen://acme.audit/index.html?v=1.0.0".into(),
                active: true,
                reload_nonce: 0,
            }]
        );

        host.events.borrow_mut().push(
            super::super::wapp_page_host::WappPageSurfaceEvent::OpenPage {
                wapp_id: "acme.audit".into(),
                page_id: "history".into(),
            },
        );
        assert!(poll(&mut state, &mut Tx::default()));
        assert_eq!(state.wapp.workspace_tabs.tabs.len(), 2);
        assert_eq!(
            state.wapp.workspace_tabs.active_key.as_deref(),
            Some("acme.audit:history")
        );
        let _ = poll(&mut state, &mut Tx::default());

        let _workspace = view(&state, false);
        let surfaces = host.surfaces.borrow();
        assert_eq!(
            surfaces.len(),
            3,
            "the existing and newly opened tab each mount"
        );
        assert_eq!(surfaces[1].key, "acme.audit:overview");
        assert_eq!(surfaces[1].active, false);
        assert_eq!(surfaces[2].key, "acme.audit:history");
        assert_eq!(surfaces[2].active, true);
        drop(surfaces);

        state.wapp.workspace_tabs.close("acme.audit:overview");
        assert!(poll(&mut state, &mut Tx::default()));
        assert_eq!(
            host.reconciles
                .borrow()
                .last()
                .map(|(keys, active)| (keys.clone(), active.clone())),
            Some((
                vec!["acme.audit:history".into()],
                Some("acme.audit:history".into())
            ))
        );
        assert!(!state
            .wapp.workspace_shell_states
            .contains_key("acme.audit:overview"));

        state.wapp.wapps[0].enabled = false;
        assert!(poll(&mut state, &mut Tx::default()));
        assert!(state.wapp.workspace_tabs.tabs.is_empty());
        assert_eq!(host.reconciles.borrow().last(), Some(&(Vec::new(), None)));
    }

    #[test]
    fn page_open_requires_the_adapter_page_capability_and_a_surface_host() {
        let host: Rc<dyn super::super::wapp_page_host::WappPageSurfaceHost> =
            Rc::new(HostProbe::default());
        let mut state = AppState::default();
        state.wapp.wapps = vec![installed_wapp()];
        state.desktop = Box::new(PageAdapter {
            supports_list: true,
            supports_pages: false,
        });
        state.wapp.wapp_page_surface_host = Some(host);
        assert!(!state.open_wapp_page_at("acme.audit", Some("overview")));

        state.desktop = Box::new(PageAdapter {
            supports_list: false,
            supports_pages: true,
        });
        assert!(!state.open_wapp_page_at("acme.audit", Some("overview")));

        state.desktop = Box::new(PageAdapter {
            supports_list: true,
            supports_pages: true,
        });
        state.wapp.wapp_page_surface_host = None;
        assert!(!state.open_wapp_page_at("acme.audit", Some("overview")));
        assert!(state.wapp.workspace_tabs.tabs.is_empty());
    }

    #[test]
    fn page_surface_is_hidden_outside_the_workspace_pages_route_and_restored_on_return() {
        let host = Rc::new(HostProbe::default());
        let mut state = AppState::default();
        state.desktop = Box::new(PageAdapter {
            supports_list: true,
            supports_pages: true,
        });
        state.wapp.wapp_page_surface_host = Some(host.clone());
        state.wapp.wapps = vec![installed_wapp()];
        state.wapp.wapps_loaded = true;

        assert!(state.open_wapp_page_at("acme.audit", Some("overview")));
        assert!(poll(&mut state, &mut Tx::default()));
        assert_eq!(
            host.reconciles.borrow().last(),
            Some(&(
                vec!["acme.audit:overview".into()],
                Some("acme.audit:overview".into())
            ))
        );

        state.select(Section::Wapps);
        let _ = poll(&mut state, &mut Tx::default());
        assert_eq!(
            host.reconciles.borrow().last(),
            Some(&(vec!["acme.audit:overview".into()], None))
        );

        state.select(Section::WorkspacePages);
        let _ = poll(&mut state, &mut Tx::default());
        assert_eq!(
            host.reconciles.borrow().last(),
            Some(&(
                vec!["acme.audit:overview".into()],
                Some("acme.audit:overview".into())
            ))
        );
    }

    #[test]
    fn session_approval_is_shown_only_for_the_current_page_generation() {
        let host = Rc::new(HostProbe::default());
        let mut state = AppState::default();
        state.desktop = Box::new(PageAdapter {
            supports_list: true,
            supports_pages: true,
        });
        state.wapp.wapp_page_surface_host = Some(host.clone());
        state.wapp.wapps = vec![installed_wapp()];
        state.wapp.wapps_loaded = true;
        assert!(state.open_wapp_page_at("acme.audit", Some("overview")));
        assert!(poll(&mut state, &mut Tx::default()));

        let tab_key = "acme.audit:overview";
        let reload_nonce = state.wapp.workspace_shell_states[tab_key].reload_nonce();
        host.events.borrow_mut().push(
            super::super::wapp_page_host::WappPageSurfaceEvent::SessionApprovalRequired {
                request_id: "approval-1".into(),
                tab_key: tab_key.into(),
                wapp_id: "acme.audit".into(),
                reload_nonce,
                connection_id: "isolated-connection".into(),
                database: "isolated_db".into(),
                schema: Some("public".into()),
            },
        );
        assert!(poll(&mut state, &mut Tx::default()));
        assert_eq!(
            state
                .wapp.wapp_session_approval
                .as_ref()
                .map(|request| request.request_id.as_str()),
            Some("approval-1")
        );
        assert_eq!(
            host.modal_parent_focus.borrow().as_slice(),
            &[(tab_key.into(), reload_nonce)],
            "the native parent receives keyboard focus while the modal is open"
        );
        let _ = view(&state, false);
        assert_eq!(
            host.surfaces.borrow().last().map(|surface| surface.active),
            Some(false),
            "the native WebView stays hidden so the root approval dialog can paint above it"
        );
        let _ = poll(&mut state, &mut Tx::default());
        assert_eq!(
            host.reconciles.borrow().last(),
            Some(&(vec![tab_key.into()], None)),
            "an approval temporarily hides the native page surface without closing the tab"
        );
        let focus_restores_before = *host.focus_restores.borrow();
        state.answer_wapp_session_approval(true);
        let _ = poll(&mut state, &mut Tx::default());
        assert_eq!(*host.focus_restores.borrow(), focus_restores_before + 1);
        assert_eq!(
            host.reconciles.borrow().last(),
            Some(&(vec![tab_key.into()], Some(tab_key.into()))),
            "answering approval restores the active page surface"
        );
        assert_eq!(
            host.session_responses.borrow().as_slice(),
            &[(
                "approval-1".into(),
                tab_key.into(),
                "acme.audit".into(),
                reload_nonce,
                true,
            )]
        );

        host.events.borrow_mut().push(
            super::super::wapp_page_host::WappPageSurfaceEvent::SessionApprovalRequired {
                request_id: "approval-stale".into(),
                tab_key: tab_key.into(),
                wapp_id: "acme.audit".into(),
                reload_nonce: reload_nonce.wrapping_add(1),
                connection_id: "isolated-connection".into(),
                database: "isolated_db".into(),
                schema: Some("private".into()),
            },
        );
        assert!(poll(&mut state, &mut Tx::default()));
        assert!(state.wapp.wapp_session_approval.is_none());
        assert_eq!(host.session_responses.borrow()[1].0, "approval-stale");
        assert!(!host.session_responses.borrow()[1].4);

        host.events.borrow_mut().push(
            super::super::wapp_page_host::WappPageSurfaceEvent::SessionApprovalRequired {
                request_id: "approval-close".into(),
                tab_key: tab_key.into(),
                wapp_id: "acme.audit".into(),
                reload_nonce,
                connection_id: "isolated-connection".into(),
                database: "isolated_db".into(),
                schema: Some("public".into()),
            },
        );
        assert!(poll(&mut state, &mut Tx::default()));
        assert!(state.wapp.wapp_session_approval.is_some());
        state.wapp.workspace_tabs.close(tab_key);
        assert!(poll(&mut state, &mut Tx::default()));
        assert!(state.wapp.wapp_session_approval.is_none());
        assert_eq!(host.session_responses.borrow()[2].0, "approval-close");
        assert!(!host.session_responses.borrow()[2].4);
    }
}
