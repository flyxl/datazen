
#![allow(dead_code)]

use crate::ui::typography;
use rune_kit::{DateValue, TimeValue};
use std::cell::RefCell;
use std::rc::Rc;

use rune::{El, Key, KeyEvent, TextEdit, Tx};

use super::field::TextField;
use super::kit::kit;
use crate::i18n::t;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TemporalKind {
    #[default]
    Date,
    Time,
    DateTime,
}

impl TemporalKind {
    fn invalid_message(self) -> &'static str {
        match self {
            TemporalKind::Date => t("cellEditor.invalidDate"),
            TemporalKind::Time => t("cellEditor.invalidTime"),
            TemporalKind::DateTime => t("cellEditor.invalidDateTime"),
        }
    }

    fn default_hint(self) -> &'static str {
        match self {
            TemporalKind::Date => "YYYY-MM-DD",
            TemporalKind::Time => "HH:MM:SS",
            TemporalKind::DateTime => "YYYY-MM-DDTHH:MM:SS",
        }
    }
}

type FieldBind<'a> = Box<dyn FnOnce(TextField<'a>) -> TextField<'a> + 'a>;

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
        pub placeholder: impl Into<String> => Into::into => Some;
        pub hint: Option<String>;
        pub nullable: bool;
        pub height: f32;
        pub width: f32 => Some;
    }

    pub fn tab_to(self, key: impl Into<String>) -> Self {
        *self.tab_target.borrow_mut() = Some(key.into());
        self
    }

    pub fn return_to(mut self, key: impl Into<String>) -> Self {
        self.return_target = Some(key.into());
        self
    }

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
