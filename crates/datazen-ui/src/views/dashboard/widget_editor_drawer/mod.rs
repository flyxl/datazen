
mod body;
mod refresh;
mod state;

#[allow(unused_imports)]
pub use refresh::{
    clamp_refresh_sec, normalize_refresh_policy, refresh_policy_to_preset, sec_to_unit_and_value,
    should_warn_refresh_sec, IntervalUnit, RefreshPreset, MIN_REFRESH_SEC, REFRESH_WARN_BELOW_SEC,
};
#[allow(unused_imports)]
pub use state::{
    default_alert, default_hidden_sql, empty_draft, AlertMetricVm, AlertOperatorVm, AlertRuleVm,
    ConnectionOptionVm, WidgetDraftVm, WidgetEditorDrawerState, WidgetEditorSelect, WidgetSaveVm,
};

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::Color;
use rune_kit::{IconButton, IconButtonVariant};

use crate::icons::ICON_X;
use crate::views::dashboard::dashboard_panel::WorkflowListItemVm;


const DRAWER_MAX_W: f32 = 448.0;
const SCRIM_ALPHA: f32 = 0.40;
const HEADER_PX: f32 = 16.0;
const HEADER_PY: f32 = 12.0;
const BODY_PAD: f32 = 16.0;
const BODY_GAP: f32 = 16.0;
const FOOTER_GAP: f32 = 8.0;


const ROOT_KEY: &str = "widget-editor-drawer";
const SAVE_KEY: &str = "widget-editor-save";


pub type DrawerStateFn<S> = Rc<dyn Fn(&mut S) -> &mut WidgetEditorDrawerState>;
type GuardedState<S> =
    Rc<dyn Fn(&mut S) -> Result<&mut WidgetEditorDrawerState, &mut rune::TextEdit>>;
type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;
type CloseFn<S> = Rc<dyn Fn(&mut S, &mut rune::Tx) + 'static>;
type SaveFn<S> = Rc<dyn Fn(&mut S, WidgetSaveVm, &mut rune::Tx) + 'static>;

pub struct WidgetEditorDrawer<'a, S: 'static> {
    state: &'a WidgetEditorDrawerState,
    user_workflows: &'a [WorkflowListItemVm],
    now_ms: i64,
    sql_editor: Option<El>,
    database_field: Option<El>,
    stock_axes: Option<(&'a [String], El)>,
    stock_save_ready: bool,
    show_view_mode: bool,
    state_fn: Option<GuardedState<S>>,
    on_close: Option<CloseFn<S>>,
    on_open_workflow_editor: Option<ActionFn<S>>,
    on_save: Option<SaveFn<S>>,
    edit_modal: bool,
    save_error: Option<&'static str>,
    monitor_dirty: bool,
    on_monitor_authorize: Option<ActionFn<S>>,
    on_monitor_revoke: Option<ActionFn<S>>,
}

pub(super) fn mount_drawer_shell(layer: &mut Vec<El>, panel: El) {
    layer.push(
        col()
            .key(format!("{ROOT_KEY}-scrim"))
            .cover_parent()
            .fill(Color::BLACK.alpha(SCRIM_ALPHA))
            .a11y_hidden(),
    );
    layer.push(
        row()
            .key(ROOT_KEY)
            .cover_parent()
            .justify_end()
            .child(panel),
    );
}

pub(super) fn drawer_panel(k: &Kit, header: El, body: El, footer: El) -> El {
    let aside = col()
        .key(format!("{ROOT_KEY}-panel"))
        .h_full()
        .w_full()
        .max_w(DRAWER_MAX_W)
        .border_sides([0.0, 0.0, 0.0, 1.0], k.c.border_base)
        .fill(k.c.bg_base)
        .child(header)
        .child(body)
        .child(footer);
    k.elevate(aside, &k.elevation.overlay)
}

pub(super) fn drawer_header(k: &Kit, title: &str, close: El) -> El {
    layout::full_row(format!("{ROOT_KEY}-header"))
        .min_h(53.0)
        .shrink()
        .items_center()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .px(HEADER_PX)
        .py(HEADER_PY)
        .child(
            k.base_text(title, TextStyle::new(14.0, 600.0))
                .key(format!("{ROOT_KEY}-title")),
        )
        .child(close)
}

pub(super) fn drawer_footer(k: &Kit, cancel: El, save: El) -> El {
    layout::full_row(format!("{ROOT_KEY}-footer"))
        .min_h(57.0)
        .shrink()
        .items_center()
        .justify_end()
        .gap(FOOTER_GAP)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
        .px(HEADER_PX)
        .py(HEADER_PY)
        .child(cancel)
        .child(save)
}

impl<'a, S: 'static> WidgetEditorDrawer<'a, S> {
    pub fn new(
        state: &'a WidgetEditorDrawerState,
        user_workflows: &'a [WorkflowListItemVm],
        now_ms: i64,
    ) -> Self {
        Self {
            state,
            user_workflows,
            now_ms,
            sql_editor: None,
            database_field: None,
            stock_axes: None,
            stock_save_ready: true,
            show_view_mode: true,
            state_fn: None,
            on_close: None,
            on_open_workflow_editor: None,
            on_save: None,
            edit_modal: false,
            save_error: None,
            monitor_dirty: false,
            on_monitor_authorize: None,
            on_monitor_revoke: None,
        }
    }

    pub(super) fn stock_axes(mut self, columns: &'a [String], preview: El) -> Self {
        self.stock_axes = Some((columns, preview));
        self
    }

    crate::ui::setters! {
        pub(super) stock_save_ready: bool;
        pub(super) show_view_mode: bool;
        pub(super) database_field: El => Some;
        pub sql_editor: El => Some;
    }

    pub fn state_fn(self, get: DrawerStateFn<S>) -> Self {
        self.guarded_state(move |state| Ok(get(state)))
    }

    pub(super) fn guarded_state(
        mut self,
        get: impl Fn(&mut S) -> Result<&mut WidgetEditorDrawerState, &mut rune::TextEdit> + 'static,
    ) -> Self {
        self.state_fn = Some(Rc::new(get));
        self
    }

    crate::ui::tx_callbacks! {
        on_close()
        pub(super) on_close_tx;
    }

    crate::ui::callbacks! {
        on_open_workflow_editor(&mut S);
        on_monitor_authorize(&mut S);
        on_monitor_revoke(&mut S);
    }

    crate::ui::tx_callbacks! {
        on_save(value: WidgetSaveVm)
        pub(super) on_save_tx;
    }

    pub(super) fn edit_modal(mut self, error: Option<&'static str>) -> Self {
        self.edit_modal = true;
        self.save_error = error;
        self
    }

    crate::ui::setters! {
        pub(super) monitor_dirty: bool;
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) {
        if !self.state.open {
            return;
        }
        let k = kit(dark);
        let aside = self.aside(&k, dark, layer);
        mount_drawer_shell(layer, aside);
    }


    fn aside(&self, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
        let panel = drawer_panel(k, self.header(k), self.body(k, dark, layer), self.footer(k));
        match (&self.on_close, self.edit_modal) {
            (Some(close), true) => {
                let close = Rc::clone(close);
                panel
                    .key("dashboard-widget-title-panel")
                    .role("dialog")
                    .label(t("dashboard.editWidget"))
                    .modal_tx(false, move |state: &mut S, tx| close(state, tx))
            }
            _ => panel,
        }
    }

    fn header(&self, k: &Kit) -> El {
        let mut close = IconButton::new(&ICON_X)
            .variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .label(t("common.close"));
        if let Some(on_close) = self.on_close.as_ref() {
            let on_close = Rc::clone(on_close);
            close = close.on_press(move |s: &mut S, tx: &mut rune::Tx| on_close(s, tx));
        }
        let close = close.build_keyed(
            k,
            if self.edit_modal {
                "dashboard-widget-title-close".to_owned()
            } else {
                format!("{ROOT_KEY}-close")
            },
        );

        let header = drawer_header(
            k,
            t(if self.state.is_new {
                "dashboard.newWidget"
            } else {
                "dashboard.editWidget"
            }),
            close,
        );
        if let Some(error) = self.save_error {
            col().w_full().shrink().child(header).child(
                text(t(error))
                    .key("dashboard-widget-edit-error")
                    .color(k.c.danger.fg)
                    .role("alert")
                    .wrap()
                    .px(16.0)
                    .py(8.0),
            )
        } else {
            header
        }
    }

    fn footer(&self, k: &Kit) -> El {
        drawer_footer(k, self.cancel_button(k), self.save_button(k))
    }

    fn cancel_button(&self, k: &Kit) -> El {
        let mut cancel = button::large(t("common.cancel"), ButtonVariant::Ghost);
        if let Some(on_close) = self.on_close.as_ref() {
            let on_close = Rc::clone(on_close);
            cancel = cancel.on_press(move |s: &mut S, tx: &mut rune::Tx| on_close(s, tx));
        }
        let key = if self.edit_modal {
            "dashboard-widget-title-cancel"
        } else {
            "widget-editor-cancel"
        };
        let cancel = cancel.build(k).h(32.0).key(key);
        if let (true, Some(close)) = (self.edit_modal, &self.on_close) {
            let close = Rc::clone(close);
            crate::ui::dialog::focused_enter(cancel, key.into(), move |s: &mut S, tx| close(s, tx))
        } else {
            cancel
        }
    }

    fn save_button(&self, k: &Kit) -> El {
        let mut save = Button::new(t("common.save"))
            .variant(ButtonVariant::Contrast)
            .control_size(ControlSize::Large);
        let key = if self.edit_modal {
            "dashboard-widget-title-save"
        } else {
            SAVE_KEY
        };
        if !self.stock_save_ready {
            return save.disabled(true).build(k).h(32.0).key(key);
        }
        if let (Some(on_save), Some(payload)) = (&self.on_save, self.state.save_payload()) {
            let on_save = Rc::clone(on_save);
            let submit = move |s: &mut S, tx: &mut rune::Tx| on_save(s, payload.clone(), tx);
            save = save.on_press(submit.clone());
            if self.edit_modal {
                return crate::ui::dialog::focused_enter(
                    save.build(k).h(32.0).key(key),
                    key.into(),
                    submit,
                );
            }
        }
        save.build(k).h(32.0).key(key)
    }
}
