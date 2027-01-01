//! Port of `windows/connection/query/ExecutionStrategyAskModal.tsx`.
//!
//! When a script holds several statements React asks which range to run: an
//! optional "current statement" card and an "entire script" card, each showing
//! a short SQL preview, plus a cancel button. Both cards are `role="button"`
//! with Enter/Space activation in React. This port keeps the same two choices
//! and routes `ExecuteCurrent` / `ExecuteEntire` / `Cancel` through an injected
//! host port — no fake IPC, script execution, timer or thread.
//!
//! ## Keys
//!
//! The dialog panel is `execution-strategy-ask-modal`; the description, the two
//! option cards and their label/preview rows, and the cancel button carry Rune
//! observation keys named after the React elements. The dialog base adds its
//! own `-title` / `-body` / `-footer` keys.
//!
//! The owner supplies borrowed SQL slices of the captured draft and the
//! display line range. The modal never owns another copy of the document.

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{Key, KeyEvent};

use crate::ui::dialog::Dialog;

pub const DIALOG_KEY: &str = "execution-strategy-ask-modal";
pub const DESC_KEY: &str = "execution-strategy-ask-desc";
pub const CURRENT_KEY: &str = "execution-strategy-run-current";
pub const ENTIRE_KEY: &str = "execution-strategy-run-entire";
pub const CANCEL_KEY: &str = "execution-strategy-cancel";

/// A display range borrowed from the exact captured execution draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatementTarget<'a> {
    pub sql: &'a str,
    pub from_line: u32,
    pub to_line: u32,
}

/// Preserve Rune's existing 120-scalar truncation semantics, without scanning
/// or copying the rest of a potentially very long document.
pub fn preview(sql: &str) -> String {
    let Some((end, _)) = sql.char_indices().nth(120) else {
        return sql.to_owned();
    };
    let mut text = String::with_capacity(end + '…'.len_utf8());
    text.push_str(&sql[..end]);
    text.push('…');
    text
}

/// React `t('query.executionStrategy.runCurrent', { from, to })`.
pub fn current_label(current: Option<&StatementTarget<'_>>) -> String {
    match current {
        Some(current) => t("query.executionStrategy.runCurrent")
            .replace("{from}", &current.from_line.to_string())
            .replace("{to}", &current.to_line.to_string()),
        None => String::new(),
    }
}

/// React `t('query.executionStrategy.runEntire', { count })`.
pub fn entire_label(statement_count: u32) -> String {
    t("query.executionStrategy.runEntire").replace("{count}", &statement_count.to_string())
}

/// The three React callbacks, forwarded to the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionStrategyAction {
    ExecuteCurrent,
    ExecuteEntire,
    Cancel,
}

pub type ExecutionStrategyActionFn<S> =
    Rc<dyn Fn(&mut S, &mut Tx, ExecutionStrategyAction) + 'static>;

fn emit<S: 'static>(
    on_action: &ExecutionStrategyActionFn<S>,
    action: ExecutionStrategyAction,
) -> impl Fn(&mut S, &mut Tx) + Clone {
    let callback = on_action.clone();
    move |s: &mut S, tx: &mut Tx| callback(s, tx, action)
}

/// A keyed, focusable option card with React's click and Enter/Space handlers.
fn option_card<S: 'static>(
    key: &str,
    label: String,
    sql_preview: String,
    action: ExecutionStrategyAction,
    on_action: &ExecutionStrategyActionFn<S>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let card = col()
        .key(key.to_owned())
        .role("button")
        .focusable(true)
        .fit_width()
        .gap(6.0)
        .padding(12.0)
        .framed(k, 8.0, k.c.surface_base)
        .hover(k.c.surface_raised)
        .child(typography::body(k, label).key(format!("{key}-label")))
        .child(
            typography::muted_code(k, sql_preview)
                .key(format!("{key}-preview"))
                .max_h(80.0)
                .clip_soft(0.0)
                .wrap_anywhere(),
        );
    let on_action = on_action.clone();
    let press = on_action.clone();
    let key = key.to_owned();
    card.on_press(move |s: &mut S, tx: &mut rune::Tx| press(s, tx, action))
        .on_key(move |s: &mut S, event: &KeyEvent, tx: &mut Tx| {
            let space = matches!(&event.key, Key::Text(value) if value.as_str() == " ");
            if (event.key != Key::Enter && !space)
                || event.mods != rune::Mods::default()
                || !tx.by_keys()
                || tx.focused() != Some(key.as_str())
            {
                return false;
            }
            if !tx.key_repeat() {
                on_action(s, tx, action);
            }
            true
        })
}

/// Render only the owner-authorized, open modal.
pub fn build<S: 'static>(
    current: Option<StatementTarget<'_>>,
    statement_count: u32,
    script: &str,
    on_action: &ExecutionStrategyActionFn<S>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    let k = kit(dark);

    let mut body = crate::ui::layout::flexible_stack("execution-strategy-ask-body-inner", 16.0)
        .py(8.0)
        .child(typography::secondary(k, t("query.executionStrategy.askDesc")).key(DESC_KEY));
    body.push_some(current.as_ref(), |current| {
        option_card::<S>(
            CURRENT_KEY,
            current_label(Some(current)),
            preview(current.sql),
            ExecutionStrategyAction::ExecuteCurrent,
            on_action,
            dark,
        )
    });
    body = body.child(option_card::<S>(
        ENTIRE_KEY,
        entire_label(statement_count),
        preview(script),
        ExecutionStrategyAction::ExecuteEntire,
        on_action,
        dark,
    ));

    let cancel = button::small(t("common.cancel"), ButtonVariant::Ghost)
        .build_keyed(k, CANCEL_KEY)
        .on_press(emit(on_action, ExecutionStrategyAction::Cancel));
    let cancel = crate::ui::dialog::focused_enter(
        cancel,
        CANCEL_KEY.to_owned(),
        emit(on_action, ExecutionStrategyAction::Cancel),
    );
    body = body.child(
        crate::ui::layout::flexible_row("execution-strategy-cancel-row")
            .justify_end()
            .child(cancel),
    );

    Dialog::new(DIALOG_KEY, t("query.executionStrategy.askTitle"))
        .open(true)
        .width(448.0)
        .body_max_height(360.0)
        .body_pad((16.0, 16.0))
        .child(body)
        .on_close_tx_with_focused_enter(emit(on_action, ExecutionStrategyAction::Cancel))
        .build(k, layer);
}
