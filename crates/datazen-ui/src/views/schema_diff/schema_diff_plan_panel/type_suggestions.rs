
use crate::ui::prelude::*;
use std::collections::HashMap;
use std::rc::Rc;

use rune::TextEdit;

use crate::commands::schema_diff::wire::{ColumnTypeOverrideVm, TypeSuggestionVm};
use crate::icons::ICON_ALERT_TRIANGLE;

pub const COMMON_MYSQL_TEXT_TYPES: [&str; 7] = [
    "VARCHAR(255)",
    "VARCHAR(128)",
    "VARCHAR(64)",
    "VARCHAR(500)",
    "TEXT",
    "MEDIUMTEXT",
    "LONGTEXT",
];

pub(super) type OverrideEditFn<S> =
    Rc<dyn for<'b, 'c> Fn(&'b mut S, &'c str, &'c str, &'c str) -> &'b mut TextEdit>;

pub(super) struct TypeSuggestionsNotice<'a, S: 'static> {
    suggestions: &'a [TypeSuggestionVm],
    overrides: &'a [ColumnTypeOverrideVm],
    override_edits: Option<&'a HashMap<String, TextEdit>>,
    on_override_edit: Option<OverrideEditFn<S>>,
    on_apply: Option<Rc<dyn Fn(&mut S) + 'static>>,
    regenerating: bool,
}

impl<'a, S: 'static> TypeSuggestionsNotice<'a, S> {
    pub(super) fn new(
        suggestions: &'a [TypeSuggestionVm],
        overrides: &'a [ColumnTypeOverrideVm],
    ) -> Self {
        Self {
            suggestions,
            overrides,
            override_edits: None,
            on_override_edit: None,
            on_apply: None,
            regenerating: false,
        }
    }

    crate::ui::setters! {
        pub(super) override_edits: Option<&'a HashMap<String, TextEdit>>;
    }

    pub(super) fn on_override_edit(
        mut self,
        f: impl for<'b, 'c> Fn(&'b mut S, &'c str, &'c str, &'c str) -> &'b mut TextEdit + 'static,
    ) -> Self {
        self.on_override_edit = Some(Rc::new(f));
        self
    }

    pub(super) fn on_apply(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_apply = Some(Rc::new(f));
        self
    }

    crate::ui::setters! {
        pub(super) regenerating: bool;
    }

    fn current_override(&self, sug: &TypeSuggestionVm) -> String {
        self.overrides
            .iter()
            .find(|o| o.table == sug.table && o.column == sug.column)
            .map(|o| o.target_type.clone())
            .or_else(|| Some(sug.current_type.clone()))
            .unwrap_or_else(|| sug.suggested_type.clone())
    }

    pub(super) fn build(self, dark: bool) -> Option<El> {
        if self.suggestions.is_empty() {
            return None;
        }
        let k = kit(dark);
        let mut card = layout::full_column("schema-diff-type-suggestions")
            .radius(4.5)
            .border(0.75, k.alpha(k.c.warning.fg, 0.30))
            .fill(k.alpha(k.c.warning.fg, 0.10))
            .padding(9.0)
            .child(
                row()
                    .key("schema-diff-type-suggestions-title")
                    .gap(4.5)
                    .center_y()
                    .child(icon(&ICON_ALERT_TRIANGLE, 9.0).color(k.c.warning.icon))
                    .child(
                        text(t("schemaDiff.typeSuggestions.title").to_owned())
                            .key("schema-diff-type-suggestions-title-text")
                            .font(type_xs_medium())
                            .color(k.c.warning.icon),
                    ),
            )
            .child(
                k.muted_text(t("schemaDiff.typeSuggestions.desc").to_owned(), type_xs())
                    .key("schema-diff-type-suggestions-desc")
                    .mt(3.0),
            );

        let mut table = layout::full_column("schema-diff-type-suggestions-table").mt(7.5);
        let mut header = layout::full_row("schema-diff-type-suggestions-header")
            .border_sides([0.0, 0.0, 1.0, 0.0], k.alpha(k.c.border_base, 0.60))
            .pb(4.5);
        for (key, label) in [
            ("column", "schemaDiff.typeSuggestions.column"),
            ("source", "schemaDiff.typeSuggestions.sourceType"),
            ("target", "schemaDiff.typeSuggestions.targetType"),
        ] {
            header = header.child(
                text(t(label).to_owned())
                    .key(format!("schema-diff-type-suggestions-header-{key}"))
                    .font(header_type())
                    .color(k.c.text_muted)
                    .pr(9.0),
            );
        }
        header = header.child(
            k.muted_text(
                t("schemaDiff.typeSuggestions.reason").to_owned(),
                header_type(),
            )
            .key("schema-diff-type-suggestions-header-reason"),
        );
        table = table.child(header);

        for sug in self.suggestions {
            table = table.child(self.suggestion_row(sug, dark));
        }
        card = card.child(table);

        let mut apply = row()
            .key("schema-diff-apply-suggestions")
            .role("button")
            .label(t("schemaDiff.typeSuggestions.apply").to_owned())
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(k.alpha(k.c.warning.fg, 0.20))
            .px(7.5)
            .py(3.0)
            .disabled(self.regenerating)
            .child(
                text(t("schemaDiff.typeSuggestions.apply").to_owned())
                    .font(type_xs_medium())
                    .color(k.c.warning.icon),
            );
        if !self.regenerating {
            apply = apply.on_optional_press(&self.on_apply);
            apply = apply.hover(k.alpha(k.c.warning.fg, 0.30));
        }
        Some(
            card.child(
                layout::full_column("schema-diff-type-suggestions-actions")
                    .mt(7.5)
                    .center_y()
                    .child(apply),
            ),
        )
    }

    fn suggestion_row(&self, sug: &TypeSuggestionVm, dark: bool) -> El {
        let k = kit(dark);
        let row_key = format!("{}.{}", sug.table, sug.column);
        let mut row_el = layout::full_row(format!("schema-diff-type-suggestion-{row_key}"))
            .center_y()
            .pt(4.5)
            .pb(4.5)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.alpha(k.c.border_base, 0.30));
        row_el = row_el
            .child(
                text(row_key.clone())
                    .key(format!("schema-diff-type-suggestion-{row_key}-name"))
                    .font(TextStyle::new(9.0, 500.0).mono())
                    .color(k.c.text_base)
                    .pr(9.0)
                    .flex_width()
                    .truncate(),
            )
            .child(
                k.muted_text(sug.source_type.clone(), type_xs().mono())
                    .key(format!("schema-diff-type-suggestion-{row_key}-source"))
                    .pr(9.0),
            );
        let target_cell = match (
            self.override_edits.and_then(|edits| edits.get(&row_key)),
            &self.on_override_edit,
        ) {
            (Some(edit), Some(accessor)) => {
                let accessor = Rc::clone(accessor);
                let mut field =
                    TextField::standard(format!("type-suggestion-input-{}", sug.column), edit)
                        .height(21.0)
                        .width(96.0)
                        .pad_x(6.0)
                        .text_style(type_xs());
                let table = sug.table.clone();
                let column = sug.column.clone();
                let initial = self.current_override(sug);
                field = field.on_edit(move |s: &mut S| accessor(s, &table, &column, &initial));
                field.build(dark)
            }
            _ => {
                let k_frozen = kit(dark);
                row()
                    .key(format!("type-suggestion-input-{}", sug.column))
                    .fill(k_frozen.c.layer_01)
                    .radius(k_frozen.radius.sm)
                    .border(0.75, k_frozen.c.border_base)
                    .h(21.0)
                    .w(96.0)
                    .center_y()
                    .pl(6.0)
                    .child(
                        text(self.current_override(sug))
                            .font(type_xs().mono())
                            .color(k_frozen.c.text_base)
                            .truncate(),
                    )
            }
        };
        row_el = row_el
            .child(
                row()
                    .key(format!("schema-diff-type-suggestion-{row_key}-target"))
                    .pr(9.0)
                    .child(target_cell),
            )
            .child(self.reason_chip(sug, dark));
        row_el
    }

    fn reason_chip(&self, sug: &TypeSuggestionVm, dark: bool) -> El {
        let k = kit(dark);
        let (fill, color, font) = if sug.is_key_or_indexed {
            (
                k.alpha(k.c.warning.fg, 0.20),
                k.c.warning.icon,
                type_ten_medium(),
            )
        } else {
            (k.c.layer_01, k.c.text_muted, type_ten())
        };
        text(sug.reason.clone())
            .key(format!(
                "schema-diff-type-suggestion-{}-{}-reason",
                sug.table, sug.column
            ))
            .font(font)
            .color(color)
            .fill(fill)
            .radius(3.0)
            .pl(4.5)
            .pr(4.5)
            .pt(1.5)
            .pb(1.5)
    }
}

fn type_xs() -> TextStyle {
    TextStyle::new(9.0, 400.0)
}

fn type_xs_medium() -> TextStyle {
    TextStyle::new(9.0, 500.0)
}

fn type_ten() -> TextStyle {
    TextStyle::new(7.5, 400.0)
}

fn type_ten_medium() -> TextStyle {
    TextStyle::new(7.5, 500.0)
}

fn header_type() -> TextStyle {
    TextStyle::new(8.25, 400.0)
}
