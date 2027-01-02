
use crate::ui::prelude::*;
mod body;

use std::rc::Rc;

use rune::{el, Color};
use rune_kit::{IconButton, IconButtonVariant};

use super::chart_widget_tile::{TileViewMode, WidgetRunStatus};
use crate::icons::ICON_X;
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::palette;


pub(super) const DRAWER_MAX_W: f32 = 768.0;
pub(super) const SCRIM_ALPHA: f32 = 0.40;
const HEADER_PX: f32 = 16.0;
const HEADER_PY: f32 = 12.0;
const INDEX_ERROR_MX: f32 = 16.0;
const INDEX_ERROR_MT: f32 = 12.0;
pub(super) const LIST_W: f32 = 224.0;
const LIST_PY: f32 = 4.0;
const ENTRY_GAP: f32 = 6.0;
const ENTRY_PX: f32 = 12.0;
const ENTRY_PY: f32 = 8.0;
const ALERT_ICON: f32 = 14.0;
const ALERT_MT: f32 = 2.0;
const TOGGLE_PX: f32 = 12.0;
const TOGGLE_PY: f32 = 6.0;
const VIEW_PX: f32 = 6.0;
const VIEW_PY: f32 = 2.0;
const NOTE_PX: f32 = 16.0;
const SPINNER_GAP: f32 = 6.0;


const ROOT_KEY: &str = "run-history-drawer";
const VIEW_TOGGLE_KEY: &str = "run-history-view-toggle";


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunIndexEntryVm {
    pub id: String,
    pub started_at: String,
    pub status: WidgetRunStatus,
    pub alert_fired: bool,
}

impl RunIndexEntryVm {
    pub fn from_wire(id: &str, started_at: &str, status: &str, alert_fired: bool) -> Self {
        Self {
            id: id.to_owned(),
            started_at: started_at.to_owned(),
            status: WidgetRunStatus::from_str(status),
            alert_fired,
        }
    }
}


crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct RunHistoryDrawerState {
        pub open: bool,
        pub index_epoch: u64,
        pub run_epoch: u64,
        pub index: Vec<RunIndexEntryVm>,
        pub selected_id: Option<String>,
        pub loading_index: bool,
        pub loading_run: bool,
        pub index_error: Option<String>,
        pub run_error: Option<String>,
        pub view_mode: TileViewMode = TileViewMode::Chart,
    }
}

impl RunHistoryDrawerState {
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

    pub fn close(&mut self) {
        *self = Self {
            index_epoch: self.index_epoch.saturating_add(1),
            run_epoch: self.run_epoch.saturating_add(1),
            ..Self::default()
        };
    }

    pub fn select(&mut self, id: &str) -> bool {
        if self.selected_id.as_deref() == Some(id) {
            return false;
        }
        self.selected_id = Some(id.to_owned());
        self.begin_run_fetch();
        true
    }

    fn begin_run_fetch(&mut self) {
        self.loading_run = true;
        self.run_error = None;
        self.run_epoch = self.run_epoch.saturating_add(1);
    }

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

    pub fn deliver_index_error(&mut self, reason: String, token: u64) -> bool {
        if !self.open || token != self.index_epoch {
            return false;
        }
        self.index_error = Some(reason);
        self.loading_index = false;
        true
    }

    pub fn complete_run(&mut self, id: &str, token: u64) -> bool {
        if token != self.run_epoch || self.run_fetch_due() != Some(id) {
            return false;
        }
        self.loading_run = false;
        true
    }

    pub fn deliver_run_error(&mut self, reason: String, token: u64) -> bool {
        if !self.open || token != self.run_epoch {
            return false;
        }
        self.run_error = Some(reason);
        self.loading_run = false;
        true
    }

    pub fn run_fetch_due(&self) -> Option<&str> {
        if self.open && self.loading_run {
            self.selected_id.as_deref()
        } else {
            None
        }
    }

    pub fn set_view_mode(&mut self, mode: TileViewMode) {
        self.view_mode = mode;
    }
}


fn status_color(status: WidgetRunStatus, k: &Kit, dark: bool) -> Color {
    match status {
        WidgetRunStatus::Ok => palette::run_ok_emerald(dark),
        WidgetRunStatus::Error => k.c.danger.fg,
        WidgetRunStatus::Timeout => palette::timeout_amber(dark),
    }
}

fn status_label(status: WidgetRunStatus) -> String {
    match status {
        WidgetRunStatus::Ok => "Ok".to_owned(),
        WidgetRunStatus::Error => "Error".to_owned(),
        WidgetRunStatus::Timeout => "Timeout".to_owned(),
    }
}

fn type_xs() -> TextStyle {
    TextStyle::new(12.0, 400.0)
}


type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;
type SelectFn<S> = Rc<dyn Fn(&mut S, String) + 'static>;
type ViewModeFn<S> = Rc<dyn Fn(&mut S, TileViewMode) + 'static>;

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

    pub(super) fn result(mut self, render: &'a dyn Fn(&Kit) -> El, chart_available: bool) -> Self {
        self.result = Some((render, chart_available));
        self
    }

    crate::ui::callbacks! {
        on_close(&mut S);
        on_select(&mut S, String);
        on_view_mode_change(&mut S, TileViewMode);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.state.open {
            return;
        }
        let k = kit(dark);
        layer.push(
            el().key(format!("{ROOT_KEY}-scrim"))
                .cover_parent()
                .fill(Color::BLACK.alpha(SCRIM_ALPHA))
                .a11y_hidden(),
        );
        layer.push(
            row()
                .key(ROOT_KEY)
                .cover_parent()
                .justify_end()
                .child(self.aside(&k, dark)),
        );
    }


    fn aside(&self, k: &Kit, dark: bool) -> El {
        let mut aside = col()
            .key(format!("{ROOT_KEY}-panel"))
            .h_full()
            .w_full()
            .max_w(DRAWER_MAX_W)
            .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_base)
            .fill(k.c.bg_base)
            .child(self.header(k));
        aside.extend_children(self.index_error_banner(k));
        let aside = k.elevate(aside, &k.elevation.overlay);
        aside.child(self.body_row(k, dark))
    }

    fn header(&self, k: &Kit) -> El {
        let close = IconButton::new(&ICON_X)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .label(t("common.close"))
            .on_optional_press(&self.on_close);
        let close = close.build_keyed(k, format!("{ROOT_KEY}-close"));

        crate::ui::layout::full_row(format!("{ROOT_KEY}-header"))
            .items_center()
            .justify_between()
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .px(HEADER_PX)
            .py(HEADER_PY)
            .child(
                col()
                    .key(format!("{ROOT_KEY}-header-titles"))
                    .min_w(0.0)
                    .child(
                        text(t("dashboard.runHistory"))
                            .key(format!("{ROOT_KEY}-title"))
                            .font(TextStyle::new(14.0, 600.0))
                            .color(k.c.text_base),
                    )
                    .child(
                        text(self.title)
                            .key(format!("{ROOT_KEY}-widget-title"))
                            .font(type_xs())
                            .color(k.c.text_muted)
                            .truncate(),
                    ),
            )
            .child(close)
    }

    fn index_error_banner(&self, k: &Kit) -> Option<El> {
        let error = self.state.index_error.clone()?;
        Banner::new(format!("{ROOT_KEY}-index-error"), error)
            .variant(BannerVariant::Boxed)
            .build(k)
            .map(|banner| banner.mx(INDEX_ERROR_MX).mt(INDEX_ERROR_MT))
    }
}
