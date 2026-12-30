//! Index connection fields, ported 1:1 from
//! `packages/frontend/src/components/connection/IndexConnectionFields.tsx`.
//!
//! React renders one labelled numeric input over `form.database`. Its onChange
//! keeps an empty string while typing, otherwise clamps `parseInt(v, 10) || 0`
//! into `0..=15`; onBlur defaults an empty value to `"0"`. Rune has no blur
//! event on a field, so [`clamp_index`] is the commit path and [`default_index`]
//! is applied on Enter (`on_submit`); the host must apply the same helpers when
//! it commits a value from elsewhere.
//!
//! ## Local contract (removal stage)
//!
//! `ConnectionFormState` has no Rust DTO in `datazen-ui`; [`IndexValue`] mirrors
//! only `database`. Remove it when the form state port lands and pass that value
//! directly.
//!
//! ## Keys
//!
//! `new-conn-database-index` (the React-form key), plus `-block` / `-label`
//! from the shared field layout.

use std::rc::Rc;

use rune::TextEdit;

use crate::ui::label::Label;
use crate::ui::prelude::*;

const ROOT: &str = "new-conn-database-index";

/// Mirror of `ConnectionFormState.database` for this field group.
#[derive(Clone, Debug, Default)]
pub struct IndexValue {
    pub database: TextEdit,
}

/// React's onChange: `""` stays empty (so the user can clear the field), all
/// other input is clamped into `0..=15`.
pub fn clamp_index(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    match crate::support::formatters::parse_decimal_prefix(raw) {
        Ok(value) => value.clamp(0, 15).to_string(),
        Err(error) if *error.kind() == std::num::IntErrorKind::PosOverflow => "15".to_owned(),
        Err(_) => "0".to_owned(),
    }
}

/// React's onBlur: an empty (or whitespace-only) value becomes `"0"`.
pub fn default_index(raw: &str) -> String {
    if raw.trim().is_empty() {
        "0".to_owned()
    } else {
        raw.to_owned()
    }
}

type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;

/// Builder for the single field. `S` owns the edited `TextEdit`.
pub struct IndexConnectionFields<'a, S: 'static> {
    value: &'a IndexValue,
    edit: EditFn<S>,
}

impl<'a, S: 'static> IndexConnectionFields<'a, S> {
    pub fn new(
        value: &'a IndexValue,
        edit: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        Self {
            value,
            edit: Rc::new(edit),
        }
    }

    pub fn build(self, dark: bool) -> El {
        let mut field = TextField::standard(ROOT, &self.value.database)
            .height(32.0)
            .pad_x(10.0)
            .placeholder("0");
        let on_edit = self.edit.clone();
        field = field.on_edit(rune::edit_access(move |s: &mut S| on_edit(s)));
        // Enter is the expressible commit boundary (Rune fields have no blur).
        let on_commit = self.edit.clone();
        field = field.on_submit(move |s: &mut S, _tx: &mut Tx| {
            let edit = on_commit(s);
            edit.text = default_index(&clamp_index(&edit.text));
        });
        crate::ui::layout::stack(format!("{ROOT}-block"), 4.0)
            .child(Label::new(format!("{ROOT}-label"), t("newConn.databaseIndex")).build(dark))
            .child(field.build(dark))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_paste_never_wraps_or_panics_at_integer_boundaries() {
        for (raw, expected) in [
            ("", ""),
            ("   +007数据库", "7"),
            ("-9223372036854775808", "0"),
            ("-9223372036854775809", "0"),
            ("+9223372036854775808", "15"),
            ("+12e5", "12"),
            ("-+1", "0"),
            ("１２", "0"),
        ] {
            assert_eq!(clamp_index(raw), expected, "{raw}");
        }
    }
}
