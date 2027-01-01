//! Query transaction confirmations and explicit favorite save dialogs.
//! The actual session and captured-editor owners bind every action through
//! the live Rune transaction so closing a dialog also restores real focus.
//! These leaves borrow presentation values; they never own another draft.

use crate::ui::prelude::*;
use std::rc::Rc;

mod aborted;
mod favorite;
mod unclosed;

pub use aborted::{build as build_aborted, ABORTED_KEY, DETAIL_KEY, ROLLBACK_KEY, SKIP_KEY};
pub use favorite::{
    build as build_favorite, CANCEL_KEY as FAVORITE_CANCEL_KEY, FAVORITE_KEY, SAVE_KEY, SQL_KEY,
    TITLE_INPUT_KEY,
};
pub use unclosed::{build as build_unclosed, BODY_KEY, CANCEL_KEY, CONFIRM_KEY, UNCLOSED_KEY};

/// Every callback the three dialogs ask the owning route to perform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryTransactionModalAction {
    ConfirmUnclosed,
    CancelUnclosed,
    AbortedRollback,
    AbortedSkip,
    FavoriteSave,
    FavoriteCancel,
}

pub type LiveAction<S> = Rc<dyn Fn(&mut S, QueryTransactionModalAction, &mut Tx)>;
pub type FavoriteNameEdit<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut rune::TextEdit>;

/// A footer button matching React's variant and real busy gate.
fn footer_button<S: 'static>(
    key: &str,
    label: &str,
    variant: ButtonVariant,
    disabled: bool,
    action: QueryTransactionModalAction,
    k: &Kit,
    live_action: LiveAction<S>,
) -> rune::El {
    let label_text = t(label).to_owned();
    let visual_label = label_text.clone();
    button::extra_large(label_text, variant)
        .disabled(disabled)
        .on_press(move |state: &mut S, tx: &mut Tx| live_action(state, action, tx))
        .label_with(move |_, ink| {
            rune::text(visual_label)
                .key("label")
                .font(rune::TextStyle::new(13.0, 600.0).lh(18.0))
                .color(ink)
        })
        .build(k)
        .key(key)
}

/// The favorite dialog's Enter-to-save guard.
pub fn can_save_favorite(name: &str) -> bool {
    !name.trim().is_empty()
}
