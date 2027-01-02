
mod plan_source;
mod requirements;
mod rollback_status;
mod type_suggestions;

use crate::ui::prelude::*;
use std::rc::Rc;

use rune::{ScrollSpec, Span, TextEdit};

use crate::commands::schema_diff::wire::{
    ColumnTypeOverrideVm, SchemaDiffPlanVm, StatementRiskVm, TypeSuggestionVm,
};
use crate::ui::toggle::Checkbox;

pub use type_suggestions::COMMON_MYSQL_TEXT_TYPES;

use plan_source::DisplayPlan;
use requirements::plan_requirements;
use rollback_status::plan_rollback_status;
use type_suggestions::TypeSuggestionsNotice;

pub type OverrideEditFn<S> =
    Rc<dyn for<'b, 'c> Fn(&'b mut S, &'c str, &'c str, &'c str) -> &'b mut TextEdit>;

pub struct SchemaDiffPlanPanel<'a, S: 'static> {
    plan: DisplayPlan<'a>,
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
        Self::from_display(DisplayPlan::legacy(plan), allow_destructive, include_indexes)
    }

    pub(crate) fn from_review(
        plan: &'a datazen_ui_api::native_schema_deploy::ReviewedPlan,
        source: &'a str,
        target: &'a str,
        allow_destructive: bool,
        include_indexes: bool,
    ) -> Self {
        Self::from_display(
            DisplayPlan::reviewed(plan, source, target),
            allow_destructive,
            include_indexes,
        )
    }

    fn from_display(plan: DisplayPlan<'a>, allow_destructive: bool, include_indexes: bool) -> Self {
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
        let plan = &self.plan;
        let warnings_empty = plan.warnings.is_empty() && plan.additional_warnings.is_empty();

        panel.push_if(!plan.same_dialect, || {
            k.warning_text(t("schemaDiff.crossDialectNote").to_owned(), type_sm())
                .key("schema-diff-cross-dialect-note")
        });

        if !plan.suggestions.is_empty() {
            panel.extend_children(self.suggestions_notice(plan.suggestions).build(dark));
        }

        if !warnings_empty {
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
            for warning in plan.warnings.iter().chain(plan.additional_warnings) {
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
                    plan.source,
                    plan.target,
                    plan.statements.len(),
                    t("schemaDiff.statements")
                ),
                type_xs(),
            )
            .key("schema-diff-plan-dialects"),
        );

        panel.extend_children(plan_requirements(plan.requirements, dark));

        let mut statements = layout::stack("schema-diff-plan-statements", 8.0)
            .max_h(192.0)
            .min_h(0.0)
            .scroll(ScrollSpec::default());
        if plan.statements.len() == 0 {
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
                            if warnings_empty {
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
            for index in 0..plan.statements.len() {
                let (sql, summary, risk) = plan.statements.at(index);
                statements = statements.child(statement_card(index, sql, summary, risk, dark));
            }
        }
        panel = panel.child(statements);

        panel.extend_children(plan_rollback_status(
            plan.statements.len(),
            plan.missing_rollbacks,
            dark,
        ));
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
    sql: &str,
    summary: &str,
    risk: StatementRiskVm,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut card = col()
        .key(format!("{index}-{}", summary))
        .w_full()
        .padding(9.0)
        .radius(3.0)
        .border(0.75, k.c.border_base)
        .fill(k.c.layer_01)
        .font(TextStyle::new(11.0, 400.0).mono());
    card = card.child(
        row()
            .key(format!("{index}-{}-header", summary))
            .gap(8.0)
            .center_y()
            .mb(4.0)
            .child(
                text(risk.wire_str().to_uppercase())
                    .key(format!("{index}-{}-risk", summary))
                    .font(TextStyle::new(10.0, 400.0).lh(16.0))
                    .color(requirements::risk_color(risk, dark)),
            )
            .child(
                text(summary.to_owned())
                    .key(format!("{index}-{}-summary", summary))
                    .font(TextStyle::new(11.0, 400.0).lh(16.0))
                    .color(k.c.text_base),
            ),
    );
    card.child(
        k.muted_text(
            sql.to_owned(),
            TextStyle::new(11.0, 400.0).lh(16.0).mono(),
        )
        .key(format!("{index}-{}-sql", summary))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::schema_diff::wire::{PlanStatementVm, RollbackCompletenessVm};
    use datazen_ui_api::native_schema_deploy::{ReviewedPlan, Risk, Statement};
    use rune::{Env, Runtime};

    #[derive(Clone)]
    struct Scene {
        reviewed: ReviewedPlan,
        legacy: SchemaDiffPlanVm,
        direct: bool,
        dark: bool,
    }

    #[test]
    fn mounted_reviewed_plan_and_original_render_contract_have_identical_keys_text_and_geometry() {
        fn render(scene: Scene) -> Vec<(Option<String>, Option<String>, [f32; 4])> {
            let mut rt = Runtime::new(
                scene,
                |s: &Scene, _| {
                    if s.direct {
                        SchemaDiffPlanPanel::<Scene>::from_review(
                            &s.reviewed,
                            &s.legacy.source_dialect,
                            &s.legacy.target_dialect,
                            false,
                            true,
                        )
                        .build(s.dark)
                    } else {
                        SchemaDiffPlanPanel::<Scene>::new(&s.legacy, false, true).build(s.dark)
                    }
                },
                (960.0, 640.0),
                Env::new(false, 1.0),
            );
            rt.frame(0.0);
            rt.elements()
                .into_iter()
                .filter(|element| !element.exiting)
                .map(|element| (element.key, element.text, element.rect))
                .collect()
        }

        for dark in [false, true] {
            for (count, complete, actual_missing, has_warnings, same_dialect) in [
                (0, true, false, false, true),
                (0, false, false, true, false),
                (1, false, false, true, false),
                (3, false, true, true, false),
                (3, true, false, false, true),
            ] {
                let statements: Vec<_> = (0..count)
                    .map(|index| Statement {
                        sql: format!("CREATE TABLE t{index} (id int)"),
                        summary: format!("Table {index}"),
                        risk: [Risk::Additive, Risk::Rewrite, Risk::Destructive][index % 3],
                        rollback_sql: (!actual_missing || index != 1)
                            .then(|| format!("DROP TABLE t{index}")),
                        requires_transaction: index % 2 == 0,
                    })
                    .collect();
                let reviewed = ReviewedPlan {
                    token: "isolated-receipt".into(),
                    statements,
                    warnings: if has_warnings {
                        vec!["warn".into(), "duplicate".into()]
                    } else {
                        vec![]
                    },
                    requirements: if has_warnings {
                        vec!["duplicate".into(), "required".into()]
                    } else {
                        vec![]
                    },
                    rollback_complete: complete,
                    transactional: true,
                };
                let missing = if complete {
                    Vec::new()
                } else {
                    let missing: Vec<_> = reviewed
                        .statements
                        .iter()
                        .filter(|statement| statement.rollback_sql.is_none())
                        .map(|statement| statement.summary.clone())
                        .collect();
                    if missing.is_empty() {
                        vec![t("schemaDiff.rollback.none").to_owned()]
                    } else {
                        missing
                    }
                };
                let legacy = SchemaDiffPlanVm {
                    source_dialect: "postgres".into(),
                    target_dialect: if same_dialect {
                        "postgres".into()
                    } else {
                        "mysql".into()
                    },
                    same_dialect,
                    warnings: reviewed
                        .warnings
                        .iter()
                        .chain(&reviewed.requirements)
                        .cloned()
                        .collect(),
                    statements: reviewed
                        .statements
                        .iter()
                        .map(|statement| PlanStatementVm {
                            sql: statement.sql.clone(),
                            summary: statement.summary.clone(),
                            risk: match statement.risk {
                                Risk::Additive => StatementRiskVm::Additive,
                                Risk::Rewrite => StatementRiskVm::Rewrite,
                                Risk::Destructive => StatementRiskVm::Destructive,
                            },
                            rollback_sql: statement.rollback_sql.clone(),
                            requires_transaction: Some(statement.requires_transaction),
                        })
                        .collect(),
                    rollback_completeness: RollbackCompletenessVm { complete, missing },
                    ..SchemaDiffPlanVm::default()
                };
                let mut scene = Scene {
                    reviewed,
                    legacy,
                    direct: false,
                    dark,
                };
                let before = render(scene.clone());
                assert!(!before.is_empty());
                scene.direct = true;
                assert_eq!(
                    before,
                    render(scene),
                    "count={count}, complete={complete}, dark={dark}"
                );
            }
        }
    }

    #[test]
    fn mounted_reviewed_rollback_status_distinguishes_partial_and_complete() {
        for (complete, missing, translation) in [
            (false, true, "schemaDiff.rollback.partial"),
            (true, false, "schemaDiff.rollback.available"),
        ] {
            let reviewed = ReviewedPlan {
                token: "actual-reviewed-plan".into(),
                statements: vec![
                    Statement {
                        sql: "A".into(),
                        summary: "first".into(),
                        risk: Risk::Additive,
                        rollback_sql: Some("UNDO A".into()),
                        requires_transaction: false,
                    },
                    Statement {
                        sql: "B".into(),
                        summary: "second".into(),
                        risk: Risk::Destructive,
                        rollback_sql: (!missing).then(|| "UNDO B".into()),
                        requires_transaction: false,
                    },
                ],
                warnings: Vec::new(),
                requirements: Vec::new(),
                rollback_complete: complete,
                transactional: true,
            };
            let mut rt = Runtime::new(
                reviewed,
                |plan: &ReviewedPlan, _| {
                    SchemaDiffPlanPanel::<ReviewedPlan>::from_review(
                        plan, "postgres", "postgres", false, true,
                    )
                    .build(false)
                },
                (960.0, 640.0),
                Env::new(false, 1.0),
            );
            rt.frame(0.0);
            let label = t(translation).replace("{count}", "1");
            let element = rt
                .elements()
                .into_iter()
                .find(|element| {
                    !element.exiting
                        && element.key.as_deref() == Some("schema-diff-rollback-status-text")
                })
                .expect("real reviewed plan rollback status");
            assert_eq!(element.text.as_deref(), Some(label.as_str()));
        }
    }
}
