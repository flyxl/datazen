
use crate::ui::prelude::*;
use std::{borrow::Borrow, rc::Rc};

use rune_kit::{IconButton, IconButtonVariant};

use crate::icons::{ICON_EXTERNAL_LINK, ICON_STAR, ICON_TRASH};
use crate::ui::copyable::{CopyButton as Copyable, CopyableError, BUTTON_SM};
use crate::ui::toggle::Checkbox;

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum HistoryEntryAction {
        Copy => "copy",
        Open => "open",
        Delete => "delete",
        Favorite => "favorite",
    }
    pub fn as_str;
}

pub use datazen_ui_api::GlobalQueryHistoryEntry as HistoryEntryVm;

type ToggleFn<S> = Box<dyn Fn(&mut S, String) + 'static>;
type ActionFn<S> = Box<dyn Fn(&mut S, HistoryEntryAction, String) + 'static>;
type CopyFn<S> = Box<dyn Fn(&mut S, String, &mut Tx) + 'static>;

pub struct HistoryEntryCard<S: 'static, E = HistoryEntryVm, N = String> {
    entry: E,
    connection_name: N,
    selected: bool,
    copied: bool,
    can_open: bool,
    read_only: bool,
    on_toggle_select: Option<ToggleFn<S>>,
    on_action: Option<ActionFn<S>>,
    on_copy: Option<CopyFn<S>>,
}

impl<S: 'static> HistoryEntryCard<S> {
    pub fn new(entry: HistoryEntryVm, connection_name: impl Into<String>) -> Self {
        Self::with_sources(entry, connection_name.into())
    }

    pub fn borrowed<'a>(
        entry: &'a HistoryEntryVm,
        connection_name: &'a str,
    ) -> HistoryEntryCard<S, &'a HistoryEntryVm, &'a str> {
        HistoryEntryCard::with_sources(entry, connection_name)
    }
}

impl<S: 'static, E: Borrow<HistoryEntryVm>, N: Into<String>> HistoryEntryCard<S, E, N> {
    fn with_sources(entry: E, connection_name: N) -> Self {
        Self {
            entry,
            connection_name,
            selected: false,
            copied: false,
            can_open: false,
            read_only: false,
            on_toggle_select: None,
            on_action: None,
            on_copy: None,
        }
    }

    crate::ui::setters! {
        pub selected: bool;
        pub copied: bool;
        pub can_open: bool;
    }

    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    pub fn on_toggle_select(mut self, f: impl Fn(&mut S, String) + 'static) -> Self {
        self.on_toggle_select = Some(Box::new(f));
        self
    }

    pub fn on_action(mut self, f: impl Fn(&mut S, HistoryEntryAction, String) + 'static) -> Self {
        self.on_action = Some(Box::new(f));
        self
    }

    pub fn on_copy(mut self, f: impl Fn(&mut S, String, &mut Tx) + 'static) -> Self {
        self.on_copy = Some(Box::new(f));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let k = crate::ui::kit::kit(dark);
        let HistoryEntryCard {
            entry,
            connection_name,
            selected,
            copied,
            can_open,
            read_only,
            on_toggle_select,
            on_action,
            on_copy,
        } = self;
        let on_action = on_action.map(Rc::new);
        let receipt = entry.borrow();
        let entry = &receipt.record;

        let id = &entry.id;
        let root_key = format!("history-entry-card-{id}");

        let (border, fill) = if selected {
            (k.alpha(k.c.bg_accent, 0.6), k.alpha(k.c.bg_accent, 0.05))
        } else {
            (k.alpha(k.c.border_base, 0.8), k.c.layer_01)
        };

        let mut meta =
            crate::ui::layout::control_group(format!("{root_key}-meta"), 8.0).flex_width();

        let mut cb = Checkbox::new(format!("{root_key}-select"), selected)
            .label(t("query.historySelectAll"));
        let selectable = on_toggle_select.is_some();
        if let Some(toggle) = on_toggle_select {
            let tid = id.clone();
            cb = cb.on_toggle(move |s: &mut S| toggle(s, tid.clone()));
        }
        meta.push_if(!read_only || selectable, || cb.build(&k));

        let dot_color = if entry.success {
            k.c.success.fg
        } else {
            k.c.danger.fg
        };
        meta = meta.child(
            row()
                .key(format!("{root_key}-status"))
                .size(6.0, 6.0)
                .shrink()
                .radius(3.0)
                .fill(dot_color),
        );

        meta = meta.child(
            k.muted_text(connection_name, k.ty.text_small_medium)
                .key(format!("{root_key}-connection"))
                .truncate()
                .max_w(180.0),
        );
        meta = meta.child(sep(&k, &root_key, "sep-conn"));

        let db_label = entry
            .database
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| t("query.historyDefaultDb"));
        meta = meta.child(
            typography::faint_caption(k, db_label)
                .key(format!("{root_key}-database"))
                .truncate()
                .max_w(140.0),
        );

        if let Some(schema) = receipt.schema.as_deref().filter(|s| !s.is_empty()) {
            meta = meta.child(sep(&k, &root_key, "sep-schema"));
            meta = meta.child(
                typography::faint_caption(k, schema)
                    .key(format!("{root_key}-schema"))
                    .truncate()
                    .max_w(120.0),
            );
        }

        meta = meta.child(sep(&k, &root_key, "sep-time"));
        meta = meta.child(
            typography::faint_caption(k, format!("{}ms", receipt.execution_time_ms))
                .key(format!("{root_key}-time")),
        );

        if let Some(rows) = receipt.rows_affected {
            meta = meta.child(sep(&k, &root_key, "sep-rows"));
            let rows_label = t("query.historyRows").replace("{count}", &rows.to_string());
            meta = meta
                .child(typography::faint_caption(k, rows_label).key(format!("{root_key}-rows")));
        }

        meta = meta.child(sep(&k, &root_key, "sep-date"));
        meta = meta.child(
            typography::faint_caption(k, entry.executed_at.as_str())
                .key(format!("{root_key}-executed-at")),
        );

        let mut actions =
            crate::ui::layout::control_group(format!("{root_key}-actions"), 6.0).shrink();

        if read_only {
            if let Some(cb) = on_copy {
                let label = if copied {
                    "query.historyCopied"
                } else {
                    "query.historyCopy"
                };
                let row_id = id.clone();
                let control_key = format!("{root_key}-action-copy");
                let cb = Rc::new(cb);
                let press = cb.clone();
                let press_id = row_id.clone();
                let button = button::small(t(label), ButtonVariant::Ghost)
                    .help(t("query.historyCopyTitle"))
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| press(s, press_id.clone(), tx))
                    .build_keyed(&k, control_key.clone());
                actions = actions.child(crate::ui::dialog::focused_enter(
                    button,
                    control_key,
                    move |s: &mut S, tx| cb(s, row_id.clone(), tx),
                ));
            }
        } else {
            let eid_action = id.clone();
            let eid_callback = id.clone();
            let action_sink = on_action.clone();
            let copy = Copyable::new(format!("{root_key}-action-copy"), &entry.sql)
                .copied(copied)
                .label(t("query.historyCopy"))
                .help(t("query.historyCopyTitle"))
                .height(BUTTON_SM)
                .on_copy_tx(move |s: &mut S, tx: &mut Tx| {
                    if let Some(ref act) = action_sink {
                        act(s, HistoryEntryAction::Copy, eid_action.clone());
                    }
                    if let Some(ref cb) = on_copy {
                        cb(s, eid_callback.clone(), tx);
                    }
                });
            actions = actions.child(copy.build::<S>(dark));
        }

        if !read_only || on_action.is_some() {
            let mut btn = button::small(t("query.historyFavorite"), ButtonVariant::Ghost)
                .icon(&ICON_STAR)
                .help(t("query.historyFavoriteTitle"));
            if let Some(act) = &on_action {
                let act = act.clone();
                let eid = id.clone();
                btn = btn
                    .on_press(move |s: &mut S| act(s, HistoryEntryAction::Favorite, eid.clone()));
            }
            let control_key = format!("{root_key}-action-favorite");
            let mut button = btn.build_keyed(&k, control_key.clone());
            if read_only {
                if let Some(act) = on_action.clone() {
                    let row_id = id.clone();
                    button = crate::ui::dialog::focused_enter(
                        button,
                        control_key,
                        move |s: &mut S, _| act(s, HistoryEntryAction::Favorite, row_id.clone()),
                    );
                }
            }
            actions = actions.child(button);
        }

        if can_open && (!read_only || on_action.is_some()) {
            let mut btn = button::small(t("query.historyOpen"), ButtonVariant::Ghost)
                .icon(&ICON_EXTERNAL_LINK)
                .help(t("query.historyOpenTitle"));
            if let Some(act) = &on_action {
                let act = act.clone();
                let eid = id.clone();
                btn = btn.on_press(move |s: &mut S| act(s, HistoryEntryAction::Open, eid.clone()));
            }
            let control_key = format!("{root_key}-action-open");
            let mut button = btn.build_keyed(&k, control_key.clone());
            if read_only {
                if let Some(act) = on_action.clone() {
                    let row_id = id.clone();
                    button = crate::ui::dialog::focused_enter(
                        button,
                        control_key,
                        move |s: &mut S, _| act(s, HistoryEntryAction::Open, row_id.clone()),
                    );
                }
            }
            actions = actions.child(button);
        }

        if !read_only || on_action.is_some() {
            let mut btn = IconButton::new(&ICON_TRASH)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .label(t("query.historyDeleteTitle"))
                .help(t("query.historyDeleteTitle"));
            if let Some(act) = &on_action {
                let act = act.clone();
                let eid = id.clone();
                btn =
                    btn.on_press(move |s: &mut S| act(s, HistoryEntryAction::Delete, eid.clone()));
            }
            let control_key = format!("{root_key}-action-delete");
            let mut button = btn.build_keyed(&k, control_key.clone());
            if read_only {
                if let Some(act) = on_action.clone() {
                    let row_id = id.clone();
                    button = crate::ui::dialog::focused_enter(
                        button,
                        control_key,
                        move |s: &mut S, _| act(s, HistoryEntryAction::Delete, row_id.clone()),
                    );
                }
            }
            actions = actions.child(button);
        }

        let header = crate::ui::layout::full_row(format!("{root_key}-header"))
            .items_center()
            .justify_between()
            .gap(8.0)
            .child(meta)
            .child(actions);

        let sql_block = text(entry.sql.as_str())
            .key(format!("{root_key}-sql"))
            .w_full()
            .max_h(96.0)
            .min_w(0.0)
            .radius(4.0)
            .fill(k.alpha(k.c.bg_base, 0.7))
            .padding(8.0)
            .font(k.ty.mono)
            .color(k.c.text_muted)
            .wrap_anywhere()
            .selectable(true);

        let mut card = crate::ui::layout::stack(root_key.clone(), 6.0)
            .radius(8.0)
            .border(1.0, border)
            .fill(fill)
            .padding(12.0)
            .child(header)
            .child(sql_block);

        if let Some(err) = entry.error_message.as_deref() {
            let err = if err == "executionFailed" {
                t("common.executionFailed")
            } else {
                err
            };
            let err_wrap = crate::ui::layout::full_row(format!("{root_key}-error"))
                .radius(4.0)
                .fill(k.alpha(k.c.danger.fg, 0.10))
                .px(8.0)
                .py(4.0)
                .child(
                    CopyableError::new(format!("{root_key}-error-msg"), err)
                        .copy_button(true)
                        .build::<S>(&k),
                );
            card = card.child(err_wrap);
        }

        card
    }
}

fn sep(k: &Kit, root_key: &str, suffix: &str) -> El {
    typography::faint_caption(k, "·").key(format!("{root_key}-{suffix}"))
}
