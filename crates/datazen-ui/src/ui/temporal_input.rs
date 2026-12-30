//! Temporal value input: a single-line editor for date, time and datetime cells.
//!
//! This is the Rune port of `packages/ui/src/TemporalValueInput.tsx` as an
//! in-place cell editor. The React control is a free-typing input with a
//! calendar popover; the Rune base keeps the typing contract and the inline
//! validation, and leaves calendar picking to a later overlay task:
//!
//! - `TemporalKind::Date` accepts `YYYY-MM-DD` and commits it verbatim.
//! - `TemporalKind::Time` accepts `H:MM` / `H:MM:SS` (one or two hour digits),
//!   checks 24h ranges and commits canonical zero-padded `HH:MM:SS`.
//! - `TemporalKind::DateTime` accepts `YYYY-MM-DD[T ]H:MM[:SS]` and commits the
//!   typed text verbatim (the separator the user typed is preserved).
//!
//! Empty input means SQL `NULL` when the input is nullable, and is refused with
//! `cellEditor.notNull` when it is not. Validation messages are the same
//! `cellEditor.invalid*` keys the React editor uses.
//!
//! ## Key convention
//!
//! | part   | key           |
//! |--------|---------------|
//! | root   | `<key>`       |
//! | field  | `<key>-input` |
//! | error  | `<key>-error` |
//! | hint   | `<key>-hint`  |
//!
//! ## Commit and cancel
//!
//! `on_actions` wires the host callbacks: `Enter` commits when the text is
//! valid, `Escape` cancels and restores, and `Tab` commits and moves focus to
//! `tab_to` (or blurs when no target was set). An invalid `Tab` stays on the
//! field and does not commit, matching the React cell host. The error state
//! paints the field border and message in `kit.c.danger`; everything else is
//! the shared `TextField` chrome.
//!
//! Unlike the React control, which paints its error only after a commit
//! attempt, the Rune base validates the current text on every build: a
//! NOT NULL empty field or malformed text shows the error row immediately.
//! This is deliberate inline feedback for an in-place editor, not a stale
//! error left behind by a wiring bug.

#![allow(dead_code)]

use crate::ui::typography;
use rune_kit::{DateValue, TimeValue};
use std::cell::RefCell;
use std::rc::Rc;

use rune::{El, Key, KeyEvent, TextEdit, Tx};

use super::field::TextField;
use super::kit::kit;
use crate::i18n::t;

/// Which temporal value the field edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TemporalKind {
    /// `YYYY-MM-DD`.
    #[default]
    Date,
    /// `HH:MM:SS` after canonicalisation.
    Time,
    /// `YYYY-MM-DDTHH:MM:SS`.
    DateTime,
}

impl TemporalKind {
    /// The error message shown when the typed text does not parse.
    fn invalid_message(self) -> &'static str {
        match self {
            TemporalKind::Date => t("cellEditor.invalidDate"),
            TemporalKind::Time => t("cellEditor.invalidTime"),
            TemporalKind::DateTime => t("cellEditor.invalidDateTime"),
        }
    }

    /// The format hint under the field (overridable with `.hint`).
    fn default_hint(self) -> &'static str {
        match self {
            TemporalKind::Date => "YYYY-MM-DD",
            TemporalKind::Time => "HH:MM:SS",
            TemporalKind::DateTime => "YYYY-MM-DDTHH:MM:SS",
        }
    }
}

type FieldBind<'a> = Box<dyn FnOnce(TextField<'a>) -> TextField<'a> + 'a>;

/// A temporal cell editor: text field, inline validation and commit keys.
pub struct TemporalValueInput<'a> {
    key: String,
    edit: &'a TextEdit,
    kind: TemporalKind,
    nullable: bool,
    label: Option<String>,
    placeholder: Option<String>,
    hint: Option<String>,
    width: Option<f32>,
    height: f32,
    tab_target: Rc<RefCell<Option<String>>>,
    return_target: Option<String>,
    binder: Option<FieldBind<'a>>,
}

impl<'a> TemporalValueInput<'a> {
    /// A field over `edit`, editing a value of `kind`, 28 points tall,
    /// nullable, filling the parent's width.
    pub fn new(key: impl Into<String>, edit: &'a TextEdit, kind: TemporalKind) -> Self {
        Self {
            key: key.into(),
            edit,
            kind,
            nullable: true,
            label: None,
            placeholder: None,
            hint: None,
            width: None,
            height: 28.0,
            tab_target: Rc::new(RefCell::new(None)),
            return_target: None,
            binder: None,
        }
    }

    crate::ui::setters! {
        pub label: impl Into<String> => Into::into => Some;
        /// Placeholder text shown while the field is empty.
        pub placeholder: impl Into<String> => Into::into => Some;
        /// Replace the format hint under the field; `None` hides it.
        pub hint: Option<String>;
        /// Whether empty input means SQL `NULL` (default) or is invalid.
        pub nullable: bool;
        /// The box's height in points (default 28).
        pub height: f32;
        /// A fixed width in points; without it the field fills its parent.
        pub width: f32 => Some;
    }

    /// Where `Tab` sends focus after a successful commit. Without a target the
    /// field commits and blurs. The target is shared with the key handler, so
    /// this call may come before or after [`Self::on_actions`].
    pub fn tab_to(self, key: impl Into<String>) -> Self {
        *self.tab_target.borrow_mut() = Some(key.into());
        self
    }

    pub fn return_to(mut self, key: impl Into<String>) -> Self {
        self.return_target = Some(key.into());
        self
    }

    /// Wire the edit accessor and the host callbacks:
    ///
    /// - `commit` receives the canonical value (`""` for a nullable empty).
    /// - `cancel` restores the original value.
    ///
    /// `Enter` commits, `Tab` commits and moves focus, `Escape` cancels. The
    /// edit accessor is also bound to the field so it can take focus.
    pub fn on_actions<S: 'static>(
        mut self,
        edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
        commit: impl Fn(&mut S, &str) + Clone + 'static,
        cancel: impl Fn(&mut S) + Clone + 'static,
    ) -> Self {
        let kind = self.kind;
        let nullable = self.nullable;
        let tab_target = Rc::clone(&self.tab_target);

        let submit_target = self.return_target.clone();
        let edit_submit = edit.clone();
        let commit_submit = commit.clone();
        let submit = move |state: &mut S, tx: &mut Tx| {
            let typed = edit_submit(state).text.clone();
            if let Ok(value) = committed_value(kind, &typed, nullable) {
                commit_submit(state, &value);
                restore_focus(tx, submit_target.as_deref());
            }
        };

        let edit_key = edit.clone();
        let commit_key = commit.clone();
        let cancel_key = cancel.clone();
        let cancel_target = self.return_target.clone();
        let key = move |state: &mut S, event: &KeyEvent, tx: &mut Tx| -> bool {
            match event.key {
                Key::Escape => {
                    cancel_key(state);
                    restore_focus(tx, cancel_target.as_deref());
                    true
                }
                Key::Tab => {
                    let typed = edit_key(state).text.clone();
                    if let Ok(value) = committed_value(kind, &typed, nullable) {
                        commit_key(state, &value);
                        match tab_target.borrow().as_deref() {
                            Some(next) => tx.focus(next, true),
                            None => tx.blur(),
                        }
                    }
                    true
                }
                _ => false,
            }
        };

        self.binder = Some(Box::new(move |field: TextField<'a>| {
            field.on_edit(edit).on_submit(submit).on_key(key)
        }));
        self
    }

    /// Build the field and its validation line.
    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let key = self.key.clone();
        let message = validation_error(self.kind, &self.edit.text, self.nullable);

        let mut field = TextField::standard(format!("{key}-input"), self.edit)
            .height(self.height)
            .placeholder(self.placeholder.clone().unwrap_or_default());
        if let Some(label) = self.label {
            field = field.label(label);
        }
        if let Some(width) = self.width {
            field = field.width(width);
        }
        let field = match self.binder {
            Some(bind) => bind(field),
            None => {
                debug_assert!(
                    false,
                    "a temporal input without on_actions cannot edit or commit"
                );
                field
            }
        };
        let field = if message.is_some() {
            field.border(1.0, k.c.danger.border)
        } else {
            field
        };

        let mut root = crate::ui::layout::stack(key.clone(), 4.0).child(field.build(dark));
        if let Some(error) = message {
            root = root.child(typography::error_caption(k, error).key(format!("{key}-error")));
        } else if let Some(hint) = &self.hint {
            root = root.child(typography::caption(k, hint.clone()).key(format!("{key}-hint")));
        }
        if let Some(width) = self.width {
            root = root.w(width);
        }
        root
    }
}

fn restore_focus(tx: &mut Tx, target: Option<&str>) {
    if let Some(target) = target {
        tx.return_focus(target, tx.by_keys());
    } else {
        tx.blur();
    }
}

/// Validate `typed` and return the canonical committed value.
///
/// `Err` carries the user-facing message; an empty nullable value commits as
/// `""` (the host maps it to SQL `NULL`).
fn committed_value(
    kind: TemporalKind,
    typed: &str,
    nullable: bool,
) -> Result<String, &'static str> {
    let time = validate(kind, typed, nullable)?;
    Ok(time.map_or_else(|| typed.to_owned(), |clock| clock.to_string()))
}

pub(crate) fn validation_error(
    kind: TemporalKind,
    typed: &str,
    nullable: bool,
) -> Option<&'static str> {
    validate(kind, typed, nullable).err()
}

// Only standalone times are normalized. Dates and timestamps retain the
// user's exact spelling, including the separator and optional seconds.
fn validate(
    kind: TemporalKind,
    typed: &str,
    nullable: bool,
) -> Result<Option<TimeValue>, &'static str> {
    if typed.is_empty() {
        return if nullable {
            Ok(None)
        } else {
            Err(t("cellEditor.notNull"))
        };
    }
    let clock = |s: &str| TimeValue::parse(s).filter(|_| s.trim() == s);
    let valid = match kind {
        TemporalKind::Time => return clock(typed).map(Some).ok_or_else(|| kind.invalid_message()),
        TemporalKind::Date => valid_date(typed),
        TemporalKind::DateTime => typed
            .split_once(['T', ' '])
            .is_some_and(|(date, time)| valid_date(date) && clock(time).is_some()),
    };
    valid.then_some(None).ok_or_else(|| kind.invalid_message())
}

fn valid_date(text: &str) -> bool {
    // SQL cell text also accepts proleptic year zero, outside the picker's
    // range. Its calendar repeats every 400 years.
    if let Some(rest) = text.strip_prefix("0000-") {
        return rest.len() == 5 && DateValue::parse(&format!("0400-{rest}")).is_some();
    }
    text.len() == 10 && DateValue::parse(text).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_cell_formats_survive_picker_validation() {
        use TemporalKind::*;
        for (kind, input, expected) in [
            (Date, "0000-02-29", "0000-02-29"),
            (DateTime, "2024-02-29 1:02", "2024-02-29 1:02"),
            (Time, "1:02", "01:02:00"),
        ] {
            assert_eq!(committed_value(kind, input, false).as_deref(), Ok(expected));
        }
        for (kind, input) in [
            (Date, "0000-02-30"),
            (Date, "2023-02-29"),
            (Time, " 9:30"),
            (Time, "09:30 "),
            (DateTime, "2024-02-29T 1:02"),
            (DateTime, "2024-02-29  1:02"),
            (DateTime, "2024-02-29T24:00"),
        ] {
            assert!(validation_error(kind, input, true).is_some(), "{input}");
        }
    }
}
