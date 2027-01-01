//! Stock Dashboard history chrome. The live tile owns the scoped display
//! lease and its retained table; the drawer holds selection and loading state
//! and mounts the supplied typed result only after the owner's admission.

use crate::ui::prelude::*;
mod body;

use std::rc::Rc;

use rune::{el, Color};
use rune_kit::{IconButton, IconButtonVariant};

use super::chart_widget_tile::{TileViewMode, WidgetRunStatus};
use crate::icons::ICON_X;
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::palette;

// ---- Geometry (Tailwind, verbatim) ------------------------------------------

/// React `max-w-3xl` on the aside.
pub(super) const DRAWER_MAX_W: f32 = 768.0;
/// React `bg-black/40` on the scrim.
pub(super) const SCRIM_ALPHA: f32 = 0.40;
/// React header `px-4 py-3`.
const HEADER_PX: f32 = 16.0;
const HEADER_PY: f32 = 12.0;
/// React index-error `mx-4 mt-3`.
const INDEX_ERROR_MX: f32 = 16.0;
const INDEX_ERROR_MT: f32 = 12.0;
/// React list column `w-56`.
pub(super) const LIST_W: f32 = 224.0;
/// React `ul` `py-1`.
const LIST_PY: f32 = 4.0;
/// React entry `gap-1.5 px-3 py-2`.
const ENTRY_GAP: f32 = 6.0;
const ENTRY_PX: f32 = 12.0;
const ENTRY_PY: f32 = 8.0;
/// React entry alert glyph `h-3.5 w-3.5 mt-0.5`.
const ALERT_ICON: f32 = 14.0;
const ALERT_MT: f32 = 2.0;
/// React toggle row `px-3 py-1.5`.
const TOGGLE_PX: f32 = 12.0;
const TOGGLE_PY: f32 = 6.0;
/// React toggle buttons `px-1.5 py-0.5`.
const VIEW_PX: f32 = 6.0;
const VIEW_PY: f32 = 2.0;
/// React centered states `px-4`.
const NOTE_PX: f32 = 16.0;
/// React spinner rows `mr-1.5`.
const SPINNER_GAP: f32 = 6.0;

// ---- Keys -------------------------------------------------------------------

/// The drawer root (React `data-testid="run-history-drawer"`).
const ROOT_KEY: &str = "run-history-drawer";
/// The view toggle row (React `data-testid="run-history-view-toggle"`).
const VIEW_TOGGLE_KEY: &str = "run-history-view-toggle";

// ---- View models ------------------------------------------------------------

/// The slice of React's `RunIndexEntry` the drawer reads (the host converts
/// the wire type; `started_at` stays the raw ISO text for the formatter).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunIndexEntryVm {
    pub id: String,
    pub started_at: String,
    pub status: WidgetRunStatus,
    pub alert_fired: bool,
}

impl RunIndexEntryVm {
    /// Build from the wire fields (`status` is the wire string; unknown
    /// values fall back to `error`, the tile's stance, so a malformed
    /// payload cannot paint a success state).
    pub fn from_wire(id: &str, started_at: &str, status: &str, alert_fired: bool) -> Self {
        Self {
            id: id.to_owned(),
            started_at: started_at.to_owned(),
            status: WidgetRunStatus::from_str(status),
            alert_fired,
        }
    }
}

// ---- State ------------------------------------------------------------------

crate::state_macros::state_with_defaults! {
    /// Every `useState` of the React component plus the open flag and the two
    /// fetch tokens, kept in the owning state `S`.
    #[derive(Clone, Debug)]
    pub struct RunHistoryDrawerState {
        /// React's `open` prop; `false` builds nothing at all.
        pub open: bool,
        /// Bumped on each resync; the index fetch's cancel token.
        pub index_epoch: u64,
        /// Bumped on each run fetch (and by resync/close); the run fetch's
        /// cancel token.
        pub run_epoch: u64,
        /// React's `index`.
        pub index: Vec<RunIndexEntryVm>,
        /// React's `selectedId` (`None` = nothing selected).
        pub selected_id: Option<String>,
        pub loading_index: bool,
        pub loading_run: bool,
        pub index_error: Option<String>,
        pub run_error: Option<String>,
        /// React's `viewMode`, seeded from the widget on every open.
        // Unused before `begin_resync` seeds it; React's literal default
        // is the widget's view mode.
        pub view_mode: TileViewMode = TileViewMode::Chart,
    }
}

impl RunHistoryDrawerState {
    /// The index effect's synchronous half (the drawer opening, or the
    /// widget changing while open): reset the selection-side state, seed the
    /// view mode, arm the index fetch and cancel anything in flight. The
    /// stale `index` and `loading_run` deliberately survive — React's effect
    /// clears neither (the loading gates hide both).
    pub fn begin_resync(&mut self, view_mode: TileViewMode) {
        self.open = true;
        self.index_epoch = self.index_epoch.saturating_add(1);
        self.run_epoch = self.run_epoch.saturating_add(1);
        self.selected_id = None;
        self.index_error = None;
        self.run_error = None;
        self.view_mode = view_mode;
        self.loading_index = true;
    }

    /// Retire the drawer and both delivery generations when its owner closes.
    pub fn close(&mut self) {
        *self = Self {
            index_epoch: self.index_epoch.saturating_add(1),
            run_epoch: self.run_epoch.saturating_add(1),
            ..Self::default()
        };
    }

    /// `handleSelect` plus the run effect's synchronous half
    /// (`setLoadingRun(true); setRunError(null)`). React's effect re-runs
    /// only when the id actually changes, so re-selecting the current entry
    /// returns `false` — nothing fetched, nothing re-armed. Display stays
    /// with the owner and is removed while the new selection acquires a lease.
    pub fn select(&mut self, id: &str) -> bool {
        if self.selected_id.as_deref() == Some(id) {
            return false;
        }
        self.selected_id = Some(id.to_owned());
        self.begin_run_fetch();
        true
    }

    /// The run effect's fetch arm under a fresh cancel token.
    fn begin_run_fetch(&mut self) {
        self.loading_run = true;
        self.run_error = None;
        self.run_epoch = self.run_epoch.saturating_add(1);
    }

    /// The index fetch's `.then` + `.finally`: the list lands, the first
    /// entry auto-selects — arming the run fetch, exactly as React's effect
    /// cascade does — and the spinner stops. A stale token (or a closed
    /// drawer) lands nothing, which is the `cancelled` guard.
    pub fn deliver_index(&mut self, entries: Vec<RunIndexEntryVm>, token: u64) -> bool {
        if !self.open || token != self.index_epoch {
            return false;
        }
        self.index = entries;
        if let Some(first) = self.index.first() {
            let id = first.id.clone();
            self.select(&id);
        }
        self.loading_index = false;
        true
    }

    /// The index fetch's `.catch` + `.finally`: the error text lands and the
    /// spinner stops. The stale list survives (React's does).
    pub fn deliver_index_error(&mut self, reason: String, token: u64) -> bool {
        if !self.open || token != self.index_epoch {
            return false;
        }
        self.index_error = Some(reason);
        self.loading_index = false;
        true
    }

    /// Mark an exact selected report ready. The owner still holds its rows.
    pub fn complete_run(&mut self, id: &str, token: u64) -> bool {
        if token != self.run_epoch || self.run_fetch_due() != Some(id) {
            return false;
        }
        self.loading_run = false;
        true
    }

    /// The run fetch failed; the owner has no admitted detail to display.
    pub fn deliver_run_error(&mut self, reason: String, token: u64) -> bool {
        if !self.open || token != self.run_epoch {
            return false;
        }
        self.run_error = Some(reason);
        self.loading_run = false;
        true
    }

    /// The run fetch the state has armed: the run id the host should fetch,
    /// with the current `run_epoch` as the delivery token. `None` while
    /// nothing is due; the host serves each epoch once.
    pub fn run_fetch_due(&self) -> Option<&str> {
        if self.open && self.loading_run {
            self.selected_id.as_deref()
        } else {
            None
        }
    }

    /// The view switch's `setViewMode`.
    pub fn set_view_mode(&mut self, mode: TileViewMode) {
        self.view_mode = mode;
    }
}

// ---- Pure derivations -------------------------------------------------------

/// React's `statusClass` ink table: ok → `text-emerald-500`, error →
/// `text-red-400` (the T069 kit danger mapping), timeout → `text-amber-400`
/// (the tile's `timeout_amber`).
fn status_color(status: WidgetRunStatus, k: &Kit, dark: bool) -> Color {
    match status {
        WidgetRunStatus::Ok => palette::run_ok_emerald(dark),
        WidgetRunStatus::Error => k.c.danger.fg,
        WidgetRunStatus::Timeout => palette::timeout_amber(dark),
    }
}

/// React's `{entry.status}` under CSS `capitalize`: 'ok' → "Ok", 'error' →
/// "Error", 'timeout' → "Timeout" (Rune has no text-transform).
fn status_label(status: WidgetRunStatus) -> String {
    match status {
        WidgetRunStatus::Ok => "Ok".to_owned(),
        WidgetRunStatus::Error => "Error".to_owned(),
        WidgetRunStatus::Timeout => "Timeout".to_owned(),
    }
}

/// React's `text-xs` (12px / 400).
fn type_xs() -> TextStyle {
    TextStyle::new(12.0, 400.0)
}

// ---- Builder ----------------------------------------------------------------

type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;
type SelectFn<S> = Rc<dyn Fn(&mut S, String) + 'static>;
type ViewModeFn<S> = Rc<dyn Fn(&mut S, TileViewMode) + 'static>;

/// Builder for the drawer, generic over the app state `S` that owns the
/// state slice (the ported-dialog pattern of T018/T069/T146).
pub struct RunHistoryDrawer<'a, S: 'static> {
    state: &'a RunHistoryDrawerState,
    title: &'a str,
    result: Option<(&'a dyn Fn(&Kit) -> El, bool)>,
    on_close: Option<ActionFn<S>>,
    on_select: Option<SelectFn<S>>,
    on_view_mode_change: Option<ViewModeFn<S>>,
}

impl<'a, S: 'static> RunHistoryDrawer<'a, S> {
    pub fn new(state: &'a RunHistoryDrawerState, title: &'a str) -> Self {
        Self {
            state,
            title,
            result: None,
            on_close: None,
            on_select: None,
            on_view_mode_change: None,
        }
    }

    /// Mount an already-authorized typed table/chart without retaining a second copy.
    pub(super) fn result(mut self, render: &'a dyn Fn(&Kit) -> El, chart_available: bool) -> Self {
        self.result = Some((render, chart_available));
        self
    }

    crate::ui::callbacks! {
        /// React `onClose` (the header button; React's scrim has no handler).
        on_close(&mut S);
        /// An index entry pressed — React's `handleSelect(entry.id)`. The host
        /// applies [`RunHistoryDrawerState::select`] (which arms the run fetch
        /// when the id changed) and dispatches `getWidgetRun` for the due epoch.
        on_select(&mut S, String);
        /// The view switch's `setViewMode` half (host-applied).
        on_view_mode_change(&mut S, TileViewMode);
    }

    /// Paints the drawer into `layer`; nothing at all while closed (React's
    /// `if (!open || !widget) return null`).
    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.state.open {
            return;
        }
        let k = kit(dark);
        // React's scrim: `absolute inset-0 bg-black/40`, `aria-hidden`, and
        // inert — only the header button closes the drawer.
        layer.push(
            el().key(format!("{ROOT_KEY}-scrim"))
                .cover_parent()
                .fill(Color::BLACK.alpha(SCRIM_ALPHA))
                .a11y_hidden(),
        );
        // React's root: `fixed inset-0 z-50 flex justify-end`; the aside is
        // the in-flow child the flex end-aligns.
        layer.push(
            row()
                .key(ROOT_KEY)
                .cover_parent()
                .justify_end()
                .child(self.aside(&k, dark)),
        );
    }

    // ---- the aside ------------------------------------------------------------

    /// React's `<aside>`: `relative flex h-full w-full max-w-3xl flex-col
    /// border-l border-edge bg-surface shadow-xl`.
    fn aside(&self, k: &Kit, dark: bool) -> El {
        let mut aside = col()
            .key(format!("{ROOT_KEY}-panel"))
            .h_full()
            .w_full()
            .max_w(DRAWER_MAX_W) // React max-w-3xl
            .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_base) // border-l
            .fill(k.c.bg_base) // bg-surface
            .child(self.header(k));
        aside.extend_children(self.index_error_banner(k));
        // React's `shadow-xl`; the dialog's elevation mapping.
        let aside = k.elevate(aside, &k.elevation.overlay);
        aside.child(self.body_row(k, dark))
    }

    /// The header strip: `flex shrink-0 items-center justify-between
    /// border-b border-edge px-4 py-3` with the title block and the ghost
    /// close button.
    fn header(&self, k: &Kit) -> El {
        let close = IconButton::new(&ICON_X)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Large) // React h-7 w-7, glyph h-4 w-4
            .label(t("common.close"))
            .on_optional_press(&self.on_close);
        let close = close.build_keyed(k, format!("{ROOT_KEY}-close"));

        crate::ui::layout::full_row(format!("{ROOT_KEY}-header"))
            .items_center()
            .justify_between()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base) // border-b
            .px(HEADER_PX)
            .py(HEADER_PY)
            .child(
                col()
                    .key(format!("{ROOT_KEY}-header-titles"))
                    .min_w(0.0) // React min-w-0
                    .child(
                        text(t("dashboard.runHistory"))
                            .key(format!("{ROOT_KEY}-title"))
                            .font(TextStyle::new(14.0, 600.0)) // text-sm font-semibold
                            .color(k.c.text_base), // text-fg
                    )
                    .child(
                        text(self.title)
                            .key(format!("{ROOT_KEY}-widget-title"))
                            .font(type_xs()) // text-xs
                            .color(k.c.text_muted) // text-fg-muted
                            .truncate(),
                    ),
            )
            .child(close)
    }

    /// React's index-error block: `mx-4 mt-3 rounded-md border
    /// border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-400` — the
    /// boxed danger banner (an empty message builds nothing, as React's
    /// falsy `indexError && …` renders nothing).
    fn index_error_banner(&self, k: &Kit) -> Option<El> {
        let error = self.state.index_error.clone()?;
        Banner::new(format!("{ROOT_KEY}-index-error"), error)
            .variant(BannerVariant::Boxed)
            .build(k)
            .map(|banner| banner.mx(INDEX_ERROR_MX).mt(INDEX_ERROR_MT))
    }
}
