
use crate::ui::prelude::*;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use rune::el;

use crate::icons::ICON_ROTATE_CW;
use crate::ui::badge::{Badge, BadgeTone};
use crate::ui::palette;
use crate::ui::spinner::{Spinner, SpinnerSize, SpinnerTone};
use crate::views::wapp_icon::{strip_leading_dot_slash, WappIcon, WappIconImages, WappIconState};

pub const LOAD_TIMEOUT_S: f64 = 10.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceTabVm {
    pub key: String,
    pub wapp_id: String,
    pub page_id: String,
    pub title: String,
    pub icon: Option<String>,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WappEntryCacheHit {
    pub version: String,
    pub entry: String,
}

#[derive(Clone, Debug, Default)]
pub struct WappEntryCache {
    hits: BTreeMap<String, WappEntryCacheHit>,
}

impl WappEntryCache {
    pub fn clear(&mut self) {
        self.hits.clear();
    }

    pub fn hit(&self, wapp_id: &str) -> Option<&WappEntryCacheHit> {
        self.hits.get(wapp_id)
    }

    pub fn set(&mut self, wapp_id: &str, version: &str, entry: &str) {
        self.hits.insert(
            wapp_id.to_owned(),
            WappEntryCacheHit {
                version: version.to_owned(),
                entry: entry.to_owned(),
            },
        );
    }

    pub fn cached_src(&self, tab: &WorkspaceTabVm) -> Option<String> {
        let hit = self.hit(&tab.wapp_id)?;
        if hit.version != tab.version {
            return None;
        }
        Some(build_page_src(&tab.wapp_id, &hit.entry, &tab.version))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum EntryPhase {
    #[default]
    Idle,
    Resolving,
    Ready {
        src: String,
    },
    Missing,
}

pub fn build_page_src(target_id: &str, entry: &str, version: &str) -> String {
    format!(
        "datazen://{}/{}?v={}",
        target_id,
        strip_leading_dot_slash(entry),
        encode_uri_component(version)
    )
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WappInlineEntry {
    pub version: String,
    pub entry: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolveStart {
    NotStarted,
    ResolvedFromSummary,
    FetchManifest,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WappPageShellState {
    ever_activated: bool,
    phase: EntryPhase,
    loaded: bool,
    failed: bool,
    reload_nonce: u32,
    resolving: bool,
    watchdog_until: Option<f64>,
    icon: WappIconState,
}

impl WappPageShellState {
    pub fn new(tab: &WorkspaceTabVm, active: bool, cache: &WappEntryCache, tx: &mut Tx) -> Self {
        let mut state = Self {
            ever_activated: active,
            phase: cache
                .cached_src(tab)
                .map(|src| EntryPhase::Ready { src })
                .unwrap_or_default(),
            loaded: false,
            failed: false,
            reload_nonce: 0,
            resolving: false,
            watchdog_until: None,
            icon: WappIconState::default(),
        };
        state.resync_watchdog(tx);
        state
    }

    pub fn sync_activation(&mut self, active: bool) {
        if active {
            self.ever_activated = true;
        }
    }

    pub fn sync_icon(&mut self, icon: Option<&str>) {
        self.icon.sync_icon(icon);
    }

    pub fn begin_resolve(
        &mut self,
        tab: &WorkspaceTabVm,
        inline: Option<&WappInlineEntry>,
        cache: &mut WappEntryCache,
        tx: &mut Tx,
    ) -> ResolveStart {
        if !self.ever_activated || self.phase != EntryPhase::Idle || self.resolving {
            return ResolveStart::NotStarted;
        }
        self.resolving = true;
        self.phase = EntryPhase::Resolving;
        if let Some(WappInlineEntry { version, entry }) =
            inline.filter(|inline| !inline.entry.is_empty())
        {
            cache.set(&tab.wapp_id, version, entry);
            self.phase = EntryPhase::Ready {
                src: build_page_src(&tab.wapp_id, entry, &tab.version),
            };
            self.resolving = false;
            self.resync_watchdog(tx);
            return ResolveStart::ResolvedFromSummary;
        }
        self.resync_watchdog(tx);
        ResolveStart::FetchManifest
    }

    pub fn resolve_answer(
        &mut self,
        tab: &WorkspaceTabVm,
        manifest: Option<(&str, &str)>,
        cache: &mut WappEntryCache,
        tx: &mut Tx,
    ) {
        if !self.resolving {
            return;
        }
        self.resolving = false;
        match manifest.filter(|(_, entry)| !entry.is_empty()) {
            Some((version, entry)) => {
                cache.set(&tab.wapp_id, version, entry);
                self.phase = EntryPhase::Ready {
                    src: build_page_src(&tab.wapp_id, entry, &tab.version),
                };
            }
            None => self.phase = EntryPhase::Missing,
        }
        self.resync_watchdog(tx);
    }

    pub fn on_load(&mut self) {
        self.loaded = true;
        self.watchdog_until = None;
    }

    pub fn on_error(&mut self) {
        self.failed = true;
        self.watchdog_until = None;
    }

    pub fn reload(&mut self, tx: &mut Tx) {
        self.failed = false;
        self.loaded = false;
        self.reload_nonce = self.reload_nonce.wrapping_add(1);
        if self.phase == EntryPhase::Missing {
            self.phase = EntryPhase::Idle;
        }
        self.resync_watchdog(tx);
    }

    pub fn tick(&mut self, now: f64) -> bool {
        if self.watchdog_until.is_some_and(|deadline| now >= deadline) {
            self.watchdog_until = None;
            self.failed = true;
            return true;
        }
        false
    }

    fn resync_watchdog(&mut self, tx: &mut Tx) {
        let now = tx.clock();
        self.watchdog_until =
            (matches!(self.phase, EntryPhase::Ready { .. }) && !self.failed && !self.loaded)
                .then(|| now + LOAD_TIMEOUT_S);
        if self.watchdog_until.is_some() {
            tx.wake_after(Duration::from_secs_f64(LOAD_TIMEOUT_S));
        }
    }

    crate::state_macros::getters! {
        pub phase: &EntryPhase => borrow;
        pub failed: bool;
        pub loaded: bool;
        pub reload_nonce: u32;
        pub ever_activated: bool;
    }
}

pub type WappPageSurface = Rc<dyn Fn(&WorkspaceTabVm, &str, bool, u32) -> Option<El>>;

pub type WappShellLens<S> = Rc<dyn Fn(&mut S) -> &mut WappPageShellState>;

pub struct WappPageShell<'a, S: 'static> {
    tab: &'a WorkspaceTabVm,
    state: &'a WappPageShellState,
    active: bool,
    images: Option<WappIconImages>,
    surface: Option<WappPageSurface>,
    lens: Option<WappShellLens<S>>,
}

impl<'a, S: 'static> WappPageShell<'a, S> {
    pub fn new(tab: &'a WorkspaceTabVm, state: &'a WappPageShellState, active: bool) -> Self {
        Self {
            tab,
            state,
            active,
            images: None,
            surface: None,
            lens: None,
        }
    }

    crate::ui::setters! {
        pub images: WappIconImages => Some;
        pub surface: WappPageSurface => Some;
    }

    pub fn shell(mut self, lens: WappShellLens<S>) -> Self {
        self.lens = Some(lens);
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let root_key = format!("wapp-page-shell-{}", self.tab.key);
        let mut root = col()
            .key(root_key.clone())
            .w_full()
            .flex_height()
            .fill(k.c.bg_base)
            .child(self.header(k, dark, &root_key))
            .child(self.body(k, dark, &root_key));
        if !self.active {
            root = root.opacity(0.0).inert().a11y_hidden();
        }
        root
    }

    fn header(&self, k: &'static Kit, dark: bool, root_key: &str) -> El {
        let mut header = row()
            .key(format!("{root_key}-header"))
            .h(36.0)
            .shrink()
            .items_center()
            .gap(8.0)
            .px(12.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);

        let mut icon = WappIcon::new(Some(&self.tab.wapp_id), self.tab.icon.as_deref())
            .key(format!("{root_key}-icon"))
            .size_pt(14.0)
            .broken(self.state.icon.is_broken());
        if let Some(images) = &self.images {
            icon = icon.images(Rc::clone(images));
        }
        header = header.child(icon.build(dark));

        header = header.child(
            text(self.tab.title.clone())
                .key(format!("{root_key}-title"))
                .font(TextStyle::new(12.0, 600.0))
                .color(k.c.text_base)
                .min_w(0.0)
                .truncate(),
        );

        header = header.child(
            Badge::new(
                format!("{root_key}-version"),
                format!("v{}", self.tab.version),
            )
            .tone(BadgeTone::Neutral)
            .pad(6.0, 0.0)
            .font(TextStyle::new(10.0, 400.0).tracking(0.25))
            .build(dark),
        );

        if self.state.failed {
            header = header
                .child(col().key(format!("{root_key}-spacer")).grow(1.0))
                .child(
                    text(t("workspace.shell.loadFailed"))
                        .key(format!("{root_key}-header-failed"))
                        .font(k.ty.small)
                        .color(palette::danger_text(dark)),
                )
                .child(self.action_button(k, format!("{root_key}-reload")));
        }
        header
    }

    fn body(&self, k: &'static Kit, dark: bool, root_key: &str) -> El {
        let branch = match self.state.phase() {
            EntryPhase::Ready { src } => self.iframe(src, root_key),
            EntryPhase::Missing => self.missing(k, dark, root_key),
            EntryPhase::Idle | EntryPhase::Resolving => self.loading(dark, root_key),
        };
        crate::ui::layout::vertical_pane(format!("{root_key}-body")).child(branch)
    }

    fn iframe(&self, src: &str, root_key: &str) -> El {
        let nonce = self.state.reload_nonce();
        let key = if nonce > 0 {
            format!("{root_key}-iframe#{nonce}")
        } else {
            format!("{root_key}-iframe")
        };
        let mut iframe = el()
            .key(key)
            .w_full()
            .h_full()
            .label(self.tab.title.clone());
        if let Some(surface) = self
            .surface
            .as_ref()
            .and_then(|surface| surface(self.tab, src, self.active, nonce))
        {
            iframe = iframe.child(surface);
        }
        iframe
    }

    fn missing(&self, k: &'static Kit, dark: bool, root_key: &str) -> El {
        crate::ui::layout::full_column(format!("{root_key}-missing"))
            .h_full()
            .center()
            .gap(12.0)
            .child(
                text(t("workspace.shell.loadFailed"))
                    .key(format!("{root_key}-missing-failed"))
                    .font(k.ty.body)
                    .color(palette::danger_text(dark)),
            )
            .child(self.action_button(k, format!("{root_key}-retry")))
    }

    fn loading(&self, dark: bool, root_key: &str) -> El {
        el().key(format!("{root_key}-loading"))
            .w_full()
            .h_full()
            .center()
            .child(
                Spinner::new(format!("{root_key}-loading-spinner"))
                    .size(SpinnerSize::Lg)
                    .tone(SpinnerTone::Muted)
                    .build(dark),
            )
    }

    fn action_button(&self, k: &'static Kit, key: String) -> El {
        let mut button = Button::new(t("workspace.shell.reload"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Large)
            .icon(&ICON_ROTATE_CW);
        if let Some(lens) = &self.lens {
            let lens = Rc::clone(lens);
            button = button.on_press(move |state: &mut S, tx: &mut Tx| lens(state).reload(tx));
        }
        button.build_keyed(k, key).shrink()
    }
}
