use crate::{
    components::sql_editor::snippets::builtin_sql_snippets,
    icons::ICON_CODE_2,
    ui::{
        prelude::*,
        toolbar::{ToolbarButton, ToolbarButtonVariant},
    },
};
use datazen_ui_api::Snippet;
use rune::{Align, Side};
use std::rc::Rc;

const LABEL_KEY: &str = "query.snippets";
const TITLE_KEY: &str = "query.snippetsTitle";
pub const TRIGGER_KEY: &str = "editor-snippets-button";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetChoice {
    Builtin(usize),
    Saved(usize),
}

pub type ToggleFn<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
pub type InsertFn<S> = Rc<dyn Fn(&mut S, &mut Tx, SnippetChoice)>;

pub fn trigger<S: 'static>(open: bool, disabled: bool, on_toggle: ToggleFn<S>, dark: bool) -> El {
    let label = t(LABEL_KEY).to_owned();
    let trigger = ToolbarButton::<S>::new(TRIGGER_KEY, label.clone())
        .icon(&ICON_CODE_2)
        .icon_only(true)
        .variant(ToolbarButtonVariant::Ghost)
        .disabled(disabled)
        .build(dark)
        .label(label)
        .help(t(TITLE_KEY))
        .expanded(open)
        .size(28.0, 28.0)
        .shrink();
    if disabled {
        trigger
    } else {
        trigger.on_press(move |s: &mut S, tx: &mut Tx| on_toggle(s, tx))
    }
}

fn menu_row<S: 'static>(
    id: &str,
    description: &str,
    prefix: &str,
    choice: SnippetChoice,
    on_insert: &InsertFn<S>,
    k: &Kit,
) -> El {
    let mut label = typography::body(k, description)
        .key(format!("snippet-{id}-label"))
        .min_w(0.0)
        .truncate();
    if !prefix.is_empty() {
        label = label.grow(1.0);
    }
    let mut row_el = row()
        .key(format!("snippet-{id}"))
        .role("menuitem")
        .focusable(true)
        .label(description)
        .gap(8.0)
        .center_y()
        .child(label);
    row_el.push_if(!prefix.is_empty(), || {
        typography::muted_code(k, prefix).key(format!("snippet-{id}-shortcut"))
    });
    let callback = on_insert.clone();
    row_el
        .w_full()
        .h(32.0)
        .shrink()
        .px(8.0)
        .radius(4.0)
        .hover(k.c.layer_02)
        .focus_highlight(k.c.layer_02)
        .on_press(move |s: &mut S, tx: &mut Tx| callback(s, tx, choice))
}

pub fn popup<S: 'static>(
    saved: &[Snippet],
    on_insert: InsertFn<S>,
    on_dismiss: ToggleFn<S>,
    dark: bool,
) -> El {
    popup_with_status(saved, on_insert, on_dismiss, dark, None)
}

pub(crate) fn popup_with_status<S: 'static>(
    saved: &[Snippet],
    on_insert: InsertFn<S>,
    on_dismiss: ToggleFn<S>,
    dark: bool,
    status: Option<&str>,
) -> El {
    let k = kit(dark);
    let mut menu = col()
        .key("snippet-menu")
        .role("menu")
        .label(t(LABEL_KEY))
        .gap(2.0)
        .focus_group()
        .w_full()
        .min_h(0.0)
        .shrink()
        .px(2.0)
        .py(4.0)
        .scroll(rune::ScrollSpec::default());
    for (index, item) in builtin_sql_snippets().iter().enumerate() {
        menu = menu.child(menu_row(
            &item.id,
            t(&item.description_key),
            &item.prefix,
            SnippetChoice::Builtin(index),
            &on_insert,
            k,
        ));
    }
    menu.push_some(status, |status| {
        k.muted_text(status, crate::ui::typography::SMALL)
            .key("snippet-saved-status")
            .role("status")
            .wrap()
    });
    for (index, item) in saved.iter().enumerate() {
        menu = menu.child(menu_row(
            &format!("saved-{index}"),
            &item.name,
            "",
            SnippetChoice::Saved(index),
            &on_insert,
            k,
        ));
    }
    col()
        .key("query-snippets-popup")
        .w(240.0)
        .min_h(0.0)
        .max_h(352.0)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .radius(8.0)
        .anchored_fit(TRIGGER_KEY, Side::Bottom, Align::Start, 0.0)
        .focus_return(TRIGGER_KEY)
        .modal_tx(true, move |s: &mut S, tx| on_dismiss(s, tx))
        .child(menu)
}
