
mod requirements;
mod rollback_status;
mod type_suggestions;

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{ScrollSpec, Span, TextEdit};

use crate::commands::schema_diff::wire::{
    ColumnTypeOverrideVm, SchemaDiffPlanVm, TypeSuggestionVm,
};
use crate::ui::toggle::Checkbox;

pub use type_suggestions::COMMON_MYSQL_TEXT_TYPES;

use requirements::plan_requirements;
use rollback_status::plan_rollback_status;
use type_suggestions::TypeSuggestionsNotice;

pub type OverrideEditFn<S> =
    Rc<dyn for<'b, 'c> Fn(&'b mut S, &'c str, &'c str, &'c str) -> &'b mut TextEdit>;

pub struct SchemaDiffPlanPanel<'a, S: 'static> {
    plan: &'a SchemaDiffPlanVm,
    allow_destructive: bool,
    include_indexes: bool,
    regenerating: bool,
    type_overrides: &'a [ColumnTypeOverrideVm],
    override_edits: Option<&'a std::collections::HashMap<String, TextEdit>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for SchemaDiffPlanPanel<'_, S> {
        on_override_edit<'b, 'c>(&'b mut S, &'c str, &'c str, &'c str) -> &'b mut TextEdit;
        on_allow_destructive(&mut S);
        on_include_indexes(&mut S);
        on_regenerate(&mut S);
        on_apply_type_overrides(&mut S);
    }
}

impl<'a, S: 'static> SchemaDiffPlanPanel<'a, S> {
    pub fn new(plan: &'a SchemaDiffPlanVm, allow_destructive: bool, include_indexes: bool) -> Self {
        Self {
            plan,
            allow_destructive,
            include_indexes,
            regenerating: false,
            type_overrides: &[],
            override_edits: None,
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        pub regenerating: bool;
        pub type_overrides: &'a [ColumnTypeOverrideVm];
        pub override_edits: Option<&'a std::collections::HashMap<String, TextEdit>>;
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let mut panel = layout::stack("schema-diff-plan", 12.0)
            .font(type_sm());

        panel = panel.child(self.options_row(dark));

        panel.push_if(!self.plan.same_dialect, || {
            k.warning_text(t("schemaDiff.crossDialectNote").to_owned(), type_sm())
                .key("schema-diff-cross-dialect-note")
        });

        let suggestions: &[TypeSuggestionVm] = match &self.plan.type_suggestions {
            Some(suggestions) if !suggestions.is_empty() => suggestions,
            _ => &[],
        };
        if !suggestions.is_empty() {
            panel.extend_children(self.suggestions_notice(suggestions).build(dark));
        }

        if !self.plan.warnings.is_empty() {
            let mut warnings = layout::stack("schema-diff-plan-warnings", 2.0)
                .padding(6.0)
                .radius(3.0)
                .border(0.75, k.alpha(k.c.warning.fg, 0.40))
                .fill(k.c.layer_01)
                .font(type_xs())
                .child(
                    k.warning_text(t("schemaDiff.warnings").to_owned(), type_xs_medium())
                        .key("schema-diff-plan-warnings-title")
                        .mb(3.0),
                );
            for warning in &self.plan.warnings {
                warnings = warnings.child(
                    text(warning.clone())
                        .key(format!("schema-diff-plan-warning-{warning}"))
                        .color(k.c.text_muted),
                );
            }
            panel = panel.child(warnings);
        }

        panel = panel.child(
            k.muted_text(
                format!(
                    "{} → {} · {} {}",
                    self.plan.source_dialect,
                    self.plan.target_dialect,
                    self.plan.statements.len(),
                    t("schemaDiff.statements")
                ),
                type_xs(),
            )
            .key("schema-diff-plan-dialects"),
        );

        panel.extend_children(plan_requirements(&self.plan.requirements, dark));

        let mut statements = layout::stack("schema-diff-plan-statements", 8.0)
            .max_h(192.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default());
        if self.plan.statements.is_empty() {
            statements = statements.child(
                layout::full_column("schema-diff-empty-plan")
                    .pl(13.0)
                    .pr(13.0)
                    .pt(9.0)
                    .pb(9.0)
                    .radius(3.0)
                    .border(0.75, k.c.border_base)
                    .fill(k.c.layer_01)
                    .child(
                        k.muted_text(
                            if self.plan.warnings.is_empty() {
                                t("schemaDiff.emptyPlanNoDiff").to_owned()
                            } else {
                                t("schemaDiff.emptyPlanSkipped").to_owned()
                            },
                            type_sm(),
                        )
                        .key("schema-diff-empty-plan-text"),
                    ),
            );
        } else {
            for (index, stmt) in self.plan.statements.iter().enumerate() {
                statements = statements.child(statement_card(index, stmt, dark));
            }
        }
        panel = panel.child(statements);

        panel.extend_children(plan_rollback_status(self.plan, dark));
        panel
    }

    fn options_row(&self, dark: bool) -> El {
        let k = kit(dark);
        let mut options = layout::full_row("schema-diff-plan-options")
            .flex_wrap()
            .center_y()
            .gap(16.0)
            .font(type_sm());

        let mut allow = Checkbox::new("schema-diff-allow-destructive", self.allow_destructive)
            .labelled_by("schema-diff-allow-destructive-text");
        if let Some(on_allow) = &self.callbacks.on_allow_destructive {
            let on_allow = Rc::clone(on_allow);
            allow = allow.on_toggle(move |s: &mut S| on_allow(s));
        }
        options = options.child(
            row()
                .key("schema-diff-allow-destructive-label")
                .gap(8.0)
                .center_y()
                .child(allow.build(k))
                .child(
                    k.base_text(t("schemaDiff.allowDestructive").to_owned(), type_sm())
                        .key("schema-diff-allow-destructive-text"),
                ),
        );

        let mut include = Checkbox::new("schema-diff-include-indexes", self.include_indexes)
            .labelled_by("schema-diff-include-indexes-text");
        if let Some(on_include) = &self.callbacks.on_include_indexes {
            let on_include = Rc::clone(on_include);
            include = include.on_toggle(move |s: &mut S| on_include(s));
        }
        options = options.child(
            layout::control_group("schema-diff-include-indexes-label", 8.0)
                .child(include.build(k))
                .child(
                    k.base_text(t("schemaDiff.includeIndexes").to_owned(), type_sm())
                        .key("schema-diff-include-indexes-text"),
                ),
        );

        let label = t("schemaDiff.regeneratePlan");
        let mut regenerate = row()
            .key("schema-diff-regenerate-plan")
            .role("button")
            .disabled(self.regenerating)
            .child(
                k.accent_text(label.to_owned(), type_sm())
                    .key("schema-diff-regenerate-text")
                    .spans(vec![Span::new(0, label.len()).underline(k.c.text_accent)]),
            );
        if !self.regenerating {
            regenerate = regenerate.on_optional_press(&self.callbacks.on_regenerate);
        }
        options.child(regenerate)
    }

    fn suggestions_notice(
        &self,
        suggestions: &'a [TypeSuggestionVm],
    ) -> TypeSuggestionsNotice<'a, S> {
        let mut notice = TypeSuggestionsNotice::new(suggestions, self.type_overrides)
            .regenerating(self.regenerating);
        if let Some(edits) = self.override_edits {
            notice = notice.override_edits(Some(edits));
        }
        if let Some(accessor) = &self.callbacks.on_override_edit {
            let accessor = Rc::clone(accessor);
            notice = notice.on_override_edit(move |s, table, column, initial| {
                accessor(s, table, column, initial)
            });
        }
        if let Some(on_apply) = &self.callbacks.on_apply_type_overrides {
            let on_apply = Rc::clone(on_apply);
            notice = notice.on_apply(move |s: &mut S| on_apply(s));
        }
        notice
    }
}

fn statement_card(
    index: usize,
    stmt: &crate::commands::schema_diff::wire::PlanStatementVm,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut card = col()
        .key(format!("{index}-{}", stmt.summary))
        .w_full()
        .padding(9.0)
        .radius(3.0)
        .border(0.75, k.c.border_base)
        .fill(k.c.layer_01)
        .font(TextStyle::new(11.0, 400.0).mono());
    card = card.child(
        row()
            .key(format!("{index}-{}-header", stmt.summary))
            .gap(8.0)
            .center_y()
            .mb(4.0)
            .child(
                text(stmt.risk.wire_str().to_uppercase())
                    .key(format!("{index}-{}-risk", stmt.summary))
                    .font(TextStyle::new(10.0, 400.0).lh(16.0))
                    .color(requirements::risk_color(stmt.risk, dark)),
            )
            .child(
                text(stmt.summary.clone())
                    .key(format!("{index}-{}-summary", stmt.summary))
                    .font(TextStyle::new(11.0, 400.0).lh(16.0))
                    .color(k.c.text_base),
            ),
    );
    card.child(
        k.muted_text(
            stmt.sql.clone(),
            TextStyle::new(11.0, 400.0).lh(16.0).mono(),
        )
        .key(format!("{index}-{}-sql", stmt.summary))
        .wrap(),
    )
}

fn type_sm() -> TextStyle {
    TextStyle::new(13.6, 400.0).lh(20.0)
}

fn type_xs() -> TextStyle {
    crate::ui::typography::SMALL
}

fn type_xs_medium() -> TextStyle {
    crate::ui::typography::SMALL_MEDIUM
}
