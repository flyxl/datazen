//! Port of `packages/frontend/src/windows/schema-diff/SchemaDiffRightPanel.tsx`
//! (T204).
//!
//! The wizard's right-hand review panel: the Plan / Deploy tab strip (the
//! deploy step's review) above a scrolling body that shows the plan panel
//! or the deploy panel for the current tab — or the "generate a plan first"
//! empty state when no plan exists yet. The wizard's step mode hides the
//! tab strip (`hideTabs`) and the deploy step hides the deploy button
//! (`hideDeployButton`).
//!
//! ## What maps where
//!
//! - The props become builder fields and are threaded into the two panel
//!   builders verbatim: [`SchemaDiffPlanPanel`] (T178) and
//!   [`SchemaDiffDeployPanel`] (T025) — including the plan panel's
//!   type-override edit contract (the host-mirrored slots and the
//!   entry-or-insert accessor).
//! - React's `Tabs` with `getTabClassName` styling is the `ui/tabs.rs`
//!   atom (`Tabs::new(key, items, active)`), whose key convention gives
//!   the tabs `schema-diff-tabs-tab-plan` / `-deploy` (derived; React's
//!   per-item testids `schema-diff-plan-tab` / `-deploy-tab` are the
//!   atom's keys here).
//! - `onTabChange(tab)` stays typed: [`SchemaDiffRightPanelTab`] in,
//!   [`SchemaDiffRightPanel::on_tab_change`] out.
//! - The empty state (`min-h-[8rem]` = 96pt) centres
//!   `schemaDiff.generatePlan`, exactly React's two branches.
//! - `flex-[1.4]` → `grow(1.4)`; `bg-surface` → `surface_base`;
//!   `border-edge` → `border_base` (the workspace-navigator convention).
//!
//! ## Keys
//!
//! React `data-testid` values stay verbatim: the root
//! `schema-diff-right-panel` and the two tab bodies `schema-diff-plan-panel`
//! / `schema-diff-deploy-panel`. Derived: the tab strip
//! `schema-diff-tabs` (the atom's `-tablist` / `-tab-{id}` children) and
//! the empty states `schema-diff-right-panel-empty`.

use crate::ui::layout;
use crate::ui::typography::KitText;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{col, El, ScrollSpec, TextEdit, TextStyle};

use crate::commands::schema_diff::wire::{
    ColumnTypeOverrideVm, SchemaDiffDeployResultVm, SchemaDiffPlanVm,
};
use crate::i18n::t;
use crate::ui::kit::kit;
use crate::ui::tabs::{TabItem, Tabs};
use crate::views::schema_diff::schema_diff_deploy_panel::SchemaDiffDeployPanel;
use crate::views::schema_diff::schema_diff_plan_panel::SchemaDiffPlanPanel;

type ConfirmProjection<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit>;

/// React `SchemaDiffRightPanelTab`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaDiffRightPanelTab {
    Plan,
    Deploy,
}

/// Shared plan/deploy options. Changing them leaves the action bindings intact.
pub(super) struct ReviewInputs<'a> {
    pub(super) allow_destructive: bool,
    pub(super) include_indexes: bool,
    pub(super) target_label: &'a str,
    pub(super) use_transaction: bool,
    pub(super) require_rollback: bool,
    pub(super) confirm_text: &'a TextEdit,
    pub(super) deploy_result: Option<&'a SchemaDiffDeployResultVm>,
}

/// The right review panel builder, generic over the owning state `S`.
pub struct SchemaDiffRightPanel<'a, S: 'static> {
    active_tab: SchemaDiffRightPanelTab,
    pub(super) inputs: ReviewInputs<'a>,
    pub(super) plan: Option<&'a SchemaDiffPlanVm>,
    regenerating: bool,
    type_overrides: &'a [ColumnTypeOverrideVm],
    override_edits: Option<&'a HashMap<String, TextEdit>>,
    deploying: bool,
    hide_deploy_button: bool,
    hide_tabs: bool,
    confirm_projection: Option<ConfirmProjection<S>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for SchemaDiffRightPanel<'_, S> {
        /// React's `onTypeOverrideChange` landing (the plan panel's contract).
        on_override_edit<'b, 'c>(&'b mut S, &'c str, &'c str, &'c str) -> &'b mut TextEdit;
        /// React's `onTabChange`.
        on_tab_change(&mut S, SchemaDiffRightPanelTab);
        /// React's `onAllowDestructiveChange`.
        on_allow_destructive(&mut S);
        /// React's `onIncludeIndexesChange`.
        on_include_indexes(&mut S);
        /// React's `onRegenerate`.
        on_regenerate(&mut S);
        /// React's `onApplyTypeOverrides`.
        on_apply_type_overrides(&mut S);
        /// React's `onUseTransactionChange`.
        on_use_transaction(&mut S);
        /// React's `onRequireRollbackChange`.
        on_require_rollback(&mut S);
        /// React's `onDeploy`.
        on_deploy(&mut S);
    }
}

impl<'a, S: 'static> SchemaDiffRightPanel<'a, S> {
    /// React's `activeTab` / `plan` / `allowDestructive` / `includeIndexes`
    /// / `targetLabel` / `useTransaction` / `requireRollback` /
    /// `confirmText` / `deploying` / `deployResult` props.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        active_tab: SchemaDiffRightPanelTab,
        plan: Option<&'a SchemaDiffPlanVm>,
        allow_destructive: bool,
        include_indexes: bool,
        target_label: &'a str,
        use_transaction: bool,
        require_rollback: bool,
        confirm_text: &'a TextEdit,
        deploying: bool,
        deploy_result: Option<&'a SchemaDiffDeployResultVm>,
    ) -> Self {
        Self {
            active_tab,
            plan,
            inputs: ReviewInputs {
                allow_destructive,
                include_indexes,
                target_label,
                use_transaction,
                require_rollback,
                confirm_text,
                deploy_result,
            },
            regenerating: false,
            type_overrides: &[],
            override_edits: None,
            callbacks: Default::default(),
            deploying,
            hide_deploy_button: false,
            hide_tabs: false,
            confirm_projection: None,
        }
    }

    crate::ui::setters! {
        /// React's `hideTabs` (default false).
        pub hide_tabs: bool;
        /// React's `hideDeployButton` (default false).
        pub hide_deploy_button: bool;
        /// React's `regenerating`.
        pub regenerating: bool;
        /// React's `typeOverrides`.
        pub type_overrides: &'a [ColumnTypeOverrideVm];
        /// The host-mirrored override edit slots (the plan panel's contract).
        pub override_edits: Option<&'a HashMap<String, TextEdit>>;
    }

    /// The confirm input's edit projection into `S` (React's
    /// `onConfirmTextChange`), the deploy panel's convention.
    pub fn on_confirm_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.confirm_projection = Some(Rc::new(f));
        self
    }

    /// Paint the panel.
    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let mut panel = col()
            .key("schema-diff-right-panel")
            .min_w(0.0)
            .min_h(0.0)
            .grow(1.4) // React flex-[1.4]
            .fill(k.c.surface_base); // bg-surface

        // --- The tab strip (React's bordered header row). ---
        let mut header = layout::full_row("schema-diff-right-panel-header")
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
        if !self.hide_tabs {
            let mut tabs = Tabs::<S>::new(
                "schema-diff-tabs",
                vec![
                    TabItem::new("plan", t("schemaDiff.stepPlan")),
                    TabItem::new("deploy", t("schemaDiff.stepReview")),
                ],
                match self.active_tab {
                    SchemaDiffRightPanelTab::Plan => "plan",
                    SchemaDiffRightPanelTab::Deploy => "deploy",
                },
            )
            .aria_label(t("common.schemaDiff"));
            if let Some(on_tab_change) = &self.callbacks.on_tab_change {
                let on_tab_change = Rc::clone(on_tab_change);
                tabs = tabs.on_change(move |s: &mut S, id| {
                    let tab = if id == "deploy" {
                        SchemaDiffRightPanelTab::Deploy
                    } else {
                        SchemaDiffRightPanelTab::Plan
                    };
                    on_tab_change(s, tab);
                });
            }
            header = header.child(tabs.build(dark));
        }
        panel = panel.child(header);

        // --- The scrolling body. ---
        let body = layout::vertical_pane("schema-diff-right-panel-body") // React flex-1
            .w_full()
            .px(17.0)
            .py(18.0) // Measured React p-4 inset, including the hidden-tab border line.
            .scroll(ScrollSpec {
                stick_bottom: false,
            });

        let (key, content) = match self.active_tab {
            SchemaDiffRightPanelTab::Plan => (
                "schema-diff-plan-panel",
                self.plan.map(|plan| self.plan_panel(plan, dark)),
            ),
            SchemaDiffRightPanelTab::Deploy => (
                "schema-diff-deploy-panel",
                self.plan.map(|plan| self.deploy_panel(plan, dark)),
            ),
        };
        let wrapper = layout::full_column(key).child(content.unwrap_or_else(|| empty_state(dark)));
        panel.child(body.child(wrapper))
    }

    /// The plan tab's panel (the T178 builder with the threaded props).
    fn plan_panel(&self, plan: &SchemaDiffPlanVm, dark: bool) -> El {
        let mut panel = SchemaDiffPlanPanel::<S>::new(
            plan,
            self.inputs.allow_destructive,
            self.inputs.include_indexes,
        )
        .regenerating(self.regenerating)
        .type_overrides(self.type_overrides)
        .override_edits(self.override_edits);
        if let Some(accessor) = &self.callbacks.on_override_edit {
            let accessor = Rc::clone(accessor);
            panel = panel.on_override_edit(move |s, table, column, initial| {
                accessor(s, table, column, initial)
            });
        }
        if let Some(f) = &self.callbacks.on_allow_destructive {
            let f = Rc::clone(f);
            panel = panel.on_allow_destructive(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.callbacks.on_include_indexes {
            let f = Rc::clone(f);
            panel = panel.on_include_indexes(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.callbacks.on_regenerate {
            let f = Rc::clone(f);
            panel = panel.on_regenerate(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.callbacks.on_apply_type_overrides {
            let f = Rc::clone(f);
            panel = panel.on_apply_type_overrides(move |s: &mut S| f(s));
        }
        panel.build(dark)
    }

    /// The deploy tab's panel (the T025 builder with the threaded props).
    fn deploy_panel(&self, plan: &SchemaDiffPlanVm, dark: bool) -> El {
        let mut panel = SchemaDiffDeployPanel::<S>::new(
            "schema-diff-deploy-panel-root",
            plan,
            self.inputs.target_label,
            self.inputs.use_transaction,
            self.inputs.require_rollback,
            self.inputs.confirm_text,
            self.deploying,
            self.inputs.deploy_result,
        )
        .hide_deploy_button(self.hide_deploy_button);
        if let Some(projection) = &self.confirm_projection {
            let projection = Rc::clone(projection);
            panel = panel.on_confirm_edit(move |s: &mut S| projection(s));
        }
        if let Some(f) = &self.callbacks.on_use_transaction {
            let f = Rc::clone(f);
            panel = panel.on_use_transaction(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.callbacks.on_require_rollback {
            let f = Rc::clone(f);
            panel = panel.on_require_rollback(move |s: &mut S| f(s));
        }
        if let Some(f) = &self.callbacks.on_deploy {
            let f = Rc::clone(f);
            panel = panel.on_deploy(move |s: &mut S| f(s));
        }
        panel.build(dark)
    }
}

/// React's empty state: the centred "generate a plan first" hint
/// (`h-full min-h-[8rem]`).
fn empty_state(dark: bool) -> El {
    let k = kit(dark);
    layout::full_column("schema-diff-right-panel-empty")
        .min_h(96.0) // React min-h-[8rem]
        .grow(1.0)
        .center()
        .child(
            k.muted_text(t("schemaDiff.generatePlan").to_owned(), type_sm())
                .key("schema-diff-right-panel-empty-text"),
        )
}

/// React `text-sm` (14px → 10.5pt).
fn type_sm() -> TextStyle {
    TextStyle::new(10.5, 400.0)
}
