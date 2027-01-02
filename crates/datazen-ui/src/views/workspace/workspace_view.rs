
use crate::ui::layout::Flexible;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use rune::{col, el, row, Cursor, El};

use crate::constants::{
    WORKSPACE_SIDEBAR_WIDTH_DEFAULT, WORKSPACE_SIDEBAR_WIDTH_MAX, WORKSPACE_SIDEBAR_WIDTH_MIN,
};
use crate::i18n::t;
use crate::ui::kit::kit;
use crate::views::wapp_icon::WappIconImages;
use crate::views::wapp_page_shell::{
    WappPageShell, WappPageShellState, WappPageSurface, WorkspaceTabVm,
};
use crate::views::workspace_default_cards::WorkspaceDefaultCards;
use crate::views::workspace_navigator::{
    OpenExtensionsSlot, OpenWappPageSlot, WorkspaceNavigator, WorkspacePageEntry,
};
use crate::views::workspace_tab_bar::{ActivateTabSlot, CloseTabSlot, WorkspaceTabBar};
use datazen_ui_api::types::wapp::WappSummary;

pub type FetchWappsSlot<S> = Rc<dyn Fn(&mut S)>;

pub type CloseByWappSlot<S> = Rc<dyn Fn(&mut S, &str)>;

pub type WorkspaceShellLens<S> =
    Rc<dyn for<'host> Fn(&'host mut S, &str) -> &'host mut WappPageShellState>;

pub use super::workspace_pages::OpenPageEventPayload;

pub struct WorkspaceView<'a, S: 'static> {
    pages: &'a [WorkspacePageEntry],
    tabs: &'a [WorkspaceTabVm],
    shell_states: &'a BTreeMap<String, WappPageShellState>,
    active_key: Option<&'a str>,
    sidebar_width: f32,
    resize_handle: Option<El>,
    on_open_extensions: Option<OpenExtensionsSlot<S>>,
    on_open_page: Option<OpenWappPageSlot<S>>,
    on_activate_tab: Option<ActivateTabSlot<S>>,
    on_close_tab: Option<CloseTabSlot<S>>,
    shell_lens: Option<WorkspaceShellLens<S>>,
    images: Option<WappIconImages>,
    surface: Option<WappPageSurface>,
}

impl<'a, S: 'static> WorkspaceView<'a, S> {
    pub fn new(
        pages: &'a [WorkspacePageEntry],
        tabs: &'a [WorkspaceTabVm],
        shell_states: &'a BTreeMap<String, WappPageShellState>,
        active_key: Option<&'a str>,
    ) -> Self {
        Self {
            pages,
            tabs,
            shell_states,
            active_key,
            sidebar_width: WORKSPACE_SIDEBAR_WIDTH_DEFAULT as f32,
            resize_handle: None,
            on_open_extensions: None,
            on_open_page: None,
            on_activate_tab: None,
            on_close_tab: None,
            shell_lens: None,
            images: None,
            surface: None,
        }
    }

    pub fn sidebar_width(mut self, width: f32) -> Self {
        self.sidebar_width = width.clamp(
            WORKSPACE_SIDEBAR_WIDTH_MIN as f32,
            WORKSPACE_SIDEBAR_WIDTH_MAX as f32,
        );
        self
    }

    crate::ui::setters! {
        pub resize_handle: El => Some;
        pub on_open_extensions: OpenExtensionsSlot<S> => Some;
        pub on_open_page: OpenWappPageSlot<S> => Some;
        pub on_activate_tab: ActivateTabSlot<S> => Some;
        pub on_close_tab: CloseTabSlot<S> => Some;
        pub shell_lens: WorkspaceShellLens<S> => Some;
        pub images: WappIconImages => Some;
        pub surface: WappPageSurface => Some;
    }

    pub(super) fn main_window(self, dark: bool) -> El {
        if self.pages.is_empty() && self.tabs.is_empty() {
            return crate::ui::layout::full_row("workspace-view")
                .h_full()
                .min_h(0.)
                .grow(1.)
                .child(self.right_column(dark));
        }
        self.build(dark)
    }

    pub fn build(mut self, dark: bool) -> El {
        let handle = self.resize_handle.take();
        row()
            .key("workspace-view")
            .w_full()
            .h_full()
            .flex_height()
            .child(self.navigator(dark))
            .child(self.resize_handle_el(dark, handle))
            .child(self.right_column(dark))
    }

    fn navigator(&self, dark: bool) -> El {
        let mut navigator =
            WorkspaceNavigator::new(self.pages, self.active_key).width(self.sidebar_width);
        if let Some(slot) = &self.on_open_extensions {
            navigator = navigator.on_open_extensions(Rc::clone(slot));
        }
        if let Some(slot) = &self.on_open_page {
            navigator = navigator.on_open_page(Rc::clone(slot));
        }
        if let Some(images) = &self.images {
            navigator = navigator.images(Rc::clone(images));
        }
        navigator.build(dark)
    }

    fn resize_handle_el(&self, dark: bool, handle: Option<El>) -> El {
        let k = kit(dark);
        let handle = match handle {
            Some(handle) => handle,
            None => el().w(1.0).h_full().shrink(),
        };
        handle
            .key("workspace-sidebar-resize")
            .w(1.0)
            .h_full()
            .shrink()
            .cursor(Cursor::ResizeColumn)
            .hover(k.alpha(k.c.bg_accent, 0.3))
            .help(t("main.sidebar.resize"))
    }

    fn right_column(&self, dark: bool) -> El {
        let mut column = col()
            .key("workspace-right")
            .min_h(0.0)
            .min_w(0.0)
            .grow(1.0);
        if let Some(bar) = self.tab_bar(dark) {
            column = column.child(bar);
        }
        column.child(if self.tabs.is_empty() {
            self.default_cards(dark)
        } else {
            self.shells(dark)
        })
    }

    fn tab_bar(&self, dark: bool) -> Option<El> {
        let mut bar = WorkspaceTabBar::new(self.tabs, self.active_key);
        if let Some(slot) = &self.on_activate_tab {
            bar = bar.on_activate(Rc::clone(slot));
        }
        if let Some(slot) = &self.on_close_tab {
            bar = bar.on_close(Rc::clone(slot));
        }
        if let Some(images) = &self.images {
            bar = bar.images(Rc::clone(images));
        }
        bar.build(dark)
    }

    fn default_cards(&self, dark: bool) -> El {
        let mut cards = WorkspaceDefaultCards::new(self.pages);
        if let Some(slot) = &self.on_open_page {
            let slot = Rc::clone(slot);
            cards = cards.on_open(Rc::new(move |state: &mut S, page: &WorkspacePageEntry| {
                slot(state, &page.wapp_id, &page.page_id);
            }));
        }
        if let Some(slot) = &self.on_open_extensions {
            cards = cards.on_open_extensions(Rc::clone(slot));
        }
        if let Some(images) = &self.images {
            cards = cards.images(Rc::clone(images));
        }
        cards.build(dark)
    }

    fn shells(&self, dark: bool) -> El {
        crate::ui::layout::vertical_pane("workspace-shells")
            .children(self.tabs.iter().map(|tab| self.shell(tab, dark)))
    }

    fn shell(&self, tab: &WorkspaceTabVm, dark: bool) -> El {
        let active = self.active_key == Some(tab.key.as_str());
        let fallback = WappPageShellState::default();
        let state = self.shell_states.get(&tab.key).unwrap_or(&fallback);
        let mut shell = WappPageShell::new(tab, state, active);
        if let Some(lens) = &self.shell_lens {
            let lens = Rc::clone(lens);
            let key = tab.key.clone();
            shell = shell.shell(Rc::new(move |state: &mut S| lens(state, &key)));
        }
        if let Some(images) = &self.images {
            shell = shell.images(Rc::clone(images));
        }
        if let Some(surface) = &self.surface {
            shell = shell.surface(Rc::clone(surface));
        }
        el().key(format!("workspace-shell-slot-{}", tab.key))
            .cover_parent()
            .child(shell.build(dark))
    }


    pub fn initial_wapp_load(wapps_loaded: bool, fetch: &FetchWappsSlot<S>, host: &mut S) {
        if wapps_loaded {
            return;
        }
        fetch(host);
    }

    pub fn resync_wapps(
        wapps: &[WappSummary],
        wapps_loaded: bool,
        open_tabs: &[WorkspaceTabVm],
        close_by_wapp: &CloseByWappSlot<S>,
        host: &mut S,
    ) {
        for id in Self::gone_wapp_ids(wapps, wapps_loaded, open_tabs) {
            close_by_wapp(host, id);
        }
    }

    pub(crate) fn gone_wapp_ids<'tabs>(
        wapps: &[WappSummary],
        wapps_loaded: bool,
        open_tabs: &'tabs [WorkspaceTabVm],
    ) -> Vec<&'tabs str> {
        if !wapps_loaded {
            return Vec::new();
        }
        let mut visited = HashSet::new();
        open_tabs
            .iter()
            .map(|tab| tab.wapp_id.as_str())
            .filter(|id| visited.insert(*id))
            .filter(|id| !wapps.iter().any(|wapp| wapp.id == *id && wapp.enabled))
            .collect()
    }

    pub fn open_page_deep_link(
        payload: &OpenPageEventPayload,
        wapps: &[WappSummary],
        open_page: &OpenWappPageSlot<S>,
        host: &mut S,
    ) -> bool {
        let (target_id, page_id) = match (payload.wapp_id.as_deref(), payload.page_id.as_deref()) {
            (Some(target_id), Some(page_id)) => (target_id, page_id),
            _ => return false,
        };
        if target_id.is_empty() || page_id.is_empty() {
            return false;
        }
        let Some(wapp) = wapps.iter().find(|wapp| wapp.id == target_id) else {
            return false;
        };
        if !wapp.enabled {
            return false;
        }
        if !wapp.pages.iter().any(|page| page.id == page_id) {
            return false;
        }
        open_page(host, target_id, page_id);
        true
    }
}
