//! Port of `packages/frontend/src/windows/schema-diff/SchemaDiffExecutionPanels.tsx`
//! (T075).
//!
//! The wizard's per-step execution surfaces, one branch per step:
//!
//! - **compare** — the loading splash while the first diffs arrive, or the
//!   three-pane row: the table list rail (T269), the column resizer, and
//!   the detail panel (the selected table's header with the copy-summary
//!   button above the schema diff panel, or the select-a-table hint).
//! - **plan** — the generating splash while the first plan arrives, the
//!   host's plan-actions row (a slot), then the right review panel (T204)
//!   pinned to the plan tab.
//! - **deploy** — the right review panel pinned to the deploy tab, with
//!   the deploy button hidden (the step's footer owns the action) and
//!   `deploying`/`deployResult` threaded from the run.
//!
//! ## What maps where
//!
//! - Every prop becomes a builder field and threads into the composed
//!   builders: [`SchemaDiffTableListPanel`] (T269), [`SchemaDiffPanel`]
//!   (the components/schema port) and [`SchemaDiffRightPanel`] (T204,
//!   twice — plan tab and deploy tab, both `hide_tabs`, the deploy one
//!   `hide_deploy_button`).
//! - `planActions: ReactNode` is a slot: [`Self::plan_actions`] takes the
//!   host's built [`El`].
//! - `clipboardFeedback` (the `'summary' | 'sql' | 'config' | null` union)
//!   becomes [`SchemaDiffClipboardFeedback`]; only `Summary` is read here
//!   (the copy button's `common.copied` swap), the other arms exist for
//!   the wizard's other copy sites.
//! - `tableListResizeRef` (the drag-to-resize handle's ref) becomes the
//!   resizer element with its hover wash; the drag itself is the
//!   `useColumnResize` host concern (T183/T307 wire it — the handle carries
//!   no interaction of its own here, exactly like the React div whose only
//!   behaviour is the attached listener).
//! - The copy button: React `variant="secondary" size="sm"` with the lucide
//!   Copy glyph → the kit button's Outline variant + Small size +
//!   [`ICON_COPY`] (the copyable-button convention).
//!
//! ## Keys
//!
//! React `data-testid` values stay verbatim: `schema-diff-detail-panel`
//! (the compare detail pane). Derived: the compare row, the resizer
//! (`schema-diff-table-list-resizer`), the compare loading splash, the
//! selected table header + name + copy button, and the generating splash.
//!
//! Deltas: pixel classes → points (×0.75); `bg-surface-alt/30` → the
//! 30%-alpha wash of the surface-alt token; `cursor-col-resize` is a host
//! cursor concern.

use crate::ui::button::KeyedButton;
use crate::ui::layout;
use crate::ui::typography::KitText;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{col, row, El, ScrollSpec, TextEdit, TextStyle};

use crate::commands::schema_diff::wire::{
    ColumnTypeOverrideVm, SchemaDiffDeployResultVm, SchemaDiffPlanVm,
};
use crate::components::schema::schema_diff_panel::{SchemaDiffPanel, TableSchemaDiffVm};
use crate::i18n::t;
use crate::icons::ICON_COPY;
use crate::ui::kit::kit;
use crate::ui::spinner::{Spinner, SpinnerSize};
use crate::views::schema_diff::schema_diff_right_panel::{
    ReviewInputs, SchemaDiffRightPanel, SchemaDiffRightPanelTab,
};
use crate::views::schema_diff::schema_diff_table_list_panel::SchemaDiffTableListPanel;
use rune_kit::{Button, ButtonVariant, ControlSize};

/// React `ExecutionStep`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaDiffExecutionStep {
    Compare,
    Plan,
    Deploy,
}

/// React `ClipboardFeedback` — the clipboard-feedback hook's canonical
/// enum (T372), re-exported for the wizard track (the `null` arm is
/// `Option::None` at the call site).
pub use crate::views::schema_diff::use_schema_diff_clipboard_feedback::SchemaDiffFeedbackKind as SchemaDiffClipboardFeedback;

/// The execution panels builder, generic over the owning state `S`.
pub struct SchemaDiffExecutionPanels<'a, S: 'static> {
    step: SchemaDiffExecutionStep,
    loading: bool,
    diffs: &'a [TableSchemaDiffVm],
    selected_diff: Option<&'a TableSchemaDiffVm>,
    selected_tables: &'a [String],
    selected_table: Option<&'a str>,
    table_has_diff: Option<&'a HashMap<String, bool>>,
    table_list_width: f32,
    clipboard_feedback: Option<SchemaDiffClipboardFeedback>,
    plan_actions: Option<El>,
    review: SchemaDiffRightPanel<'a, S>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for SchemaDiffExecutionPanels<'_, S> {
        /// React's `onSelectTable`.
        on_select_table(&mut S, String);
        /// React's `onCopySummary`.
        on_copy_summary(&mut S);
    }
}

// Bind handlers directly on the child. Replaying these through another
// set of closures on each build needlessly duplicates every review action.
macro_rules! review_actions {
    ($($action:ident),+ $(,)?) => {
        $(
            pub fn $action(mut self, f: impl Fn(&mut S) + 'static) -> Self {
                self.review = self.review.$action(f);
                self
            }
        )+
    };
}

impl<'a, S: 'static> SchemaDiffExecutionPanels<'a, S> {
    review_actions! {
        on_regenerate, on_allow_destructive, on_include_indexes,
        on_apply_type_overrides, on_use_transaction, on_require_rollback, on_deploy,
    }

    pub fn on_override_edit(
        mut self,
        f: impl for<'b, 'c> Fn(&'b mut S, &'c str, &'c str, &'c str) -> &'b mut TextEdit + 'static,
    ) -> Self {
        self.review = self.review.on_override_edit(f);
        self
    }

    /// React's core props: the step, the loading flag, the diffs, the
    /// selected table state and the plan-side inputs.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        step: SchemaDiffExecutionStep,
        loading: bool,
        diffs: &'a [TableSchemaDiffVm],
        selected_diff: Option<&'a TableSchemaDiffVm>,
        selected_tables: &'a [String],
        selected_table: Option<&'a str>,
        table_list_width: f32,
        plan: Option<&'a SchemaDiffPlanVm>,
    ) -> Self {
        let deploy = step == SchemaDiffExecutionStep::Deploy;
        let tab = if deploy {
            SchemaDiffRightPanelTab::Deploy
        } else {
            SchemaDiffRightPanelTab::Plan
        };
        let review = SchemaDiffRightPanel::new(
            tab,
            plan,
            false,
            false,
            "",
            false,
            false,
            empty_edit(),
            deploy && loading,
            None,
        )
        .regenerating(loading && plan.is_some())
        .hide_tabs(true)
        .hide_deploy_button(deploy);
        Self {
            step,
            loading,
            diffs,
            selected_diff,
            selected_tables,
            selected_table,
            table_has_diff: None,
            table_list_width,
            clipboard_feedback: None,
            review,
            plan_actions: None,
            callbacks: Default::default(),
        }
    }

    crate::ui::setters! {
        /// React's `tableHasDiff` (the rail's badges; `undefined` renders none,
        /// and the compare step passes it only when diffs exist).
        pub table_has_diff: Option<&'a HashMap<String, bool>>;
        /// React's `clipboardFeedback`.
        pub clipboard_feedback: Option<SchemaDiffClipboardFeedback>;
        /// React's `planActions` slot (a host-built element).
        pub plan_actions: Option<El>;
    }

    /// React's `allowDestructive` / `includeIndexes` / `targetLabel` /
    /// `useTransaction` / `requireRollback` / `confirmText` /
    /// `deployResult` (the plan and deploy tabs' threading).
    #[allow(clippy::too_many_arguments)]
    pub fn review_inputs(
        mut self,
        allow_destructive: bool,
        include_indexes: bool,
        target_label: &'a str,
        use_transaction: bool,
        require_rollback: bool,
        confirm_text: &'a TextEdit,
        deploy_result: Option<&'a SchemaDiffDeployResultVm>,
    ) -> Self {
        self.review.inputs = ReviewInputs {
            allow_destructive,
            include_indexes,
            target_label,
            use_transaction,
            require_rollback,
            confirm_text,
            deploy_result: if self.step == SchemaDiffExecutionStep::Deploy {
                deploy_result
            } else {
                None
            },
        };
        self
    }

    /// React's `typeOverrides` and the host-mirrored edit slots (the plan
    /// panel's contract).
    pub fn type_overrides(
        mut self,
        overrides: &'a [ColumnTypeOverrideVm],
        edits: Option<&'a HashMap<String, TextEdit>>,
    ) -> Self {
        self.review = self.review.type_overrides(overrides).override_edits(edits);
        self
    }

    /// The confirm input's edit projection (React's
    /// `onConfirmTextChange`).
    pub fn on_confirm_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + Clone + 'static,
    ) -> Self {
        self.review = self.review.on_confirm_edit(f);
        self
    }

    /// Paint the active step's surface.
    pub fn build(self, dark: bool) -> El {
        match self.step {
            SchemaDiffExecutionStep::Compare => self.compare_step(dark),
            SchemaDiffExecutionStep::Plan => self.plan_step(dark),
            SchemaDiffExecutionStep::Deploy => self.deploy_step(dark),
        }
    }

    // ---- compare -------------------------------------------------------------

    fn compare_step(&self, dark: bool) -> El {
        let k = kit(dark);
        let step = layout::flexible_column("schema-diff-compare-step")
            .min_h(0.0)
            .grow(1.0); // overflow-hidden -> the min-size rule + the scroll children
                        // The first-load splash: a spinner while no diff has arrived.
        if self.loading && self.diffs.is_empty() {
            return step.child(
                row()
                    .key("schema-diff-compare-loading")
                    .grow(1.0)
                    .center()
                    .gap(6.0) // React gap-2
                    .child(
                        Spinner::new("schema-diff-compare-spinner")
                            .size(SpinnerSize::Lg)
                            .build(dark),
                    )
                    .child(
                        k.muted_text(t("schemaDiff.compare").to_owned(), type_sm())
                            .key("schema-diff-compare-loading-text"),
                    ),
            );
        }

        // The three-pane row.
        let mut panes = row()
            .key("schema-diff-compare-row")
            .min_h(0.0)
            .grow(1.0)
            .w_full()
            .radius(4.5) // React rounded-lg
            .border(0.75, k.c.border_base)
            .clip_rounded(4.5); // overflow-hidden: children clipped to the corner

        // 1) the table list rail (flex-none, pinned width) — the diff
        //    badges only exist once diffs arrived.
        let mut rail =
            SchemaDiffTableListPanel::<S>::new(self.selected_tables, self.selected_table)
                .width(self.table_list_width);
        let has_diff_map = if self.diffs.is_empty() {
            None
        } else {
            self.table_has_diff
        };
        rail = rail.table_has_diff(has_diff_map);
        if let Some(on_select) = &self.callbacks.on_select_table {
            let on_select = Rc::clone(on_select);
            rail = rail.on_select(move |s: &mut S, table| on_select(s, table));
        }
        panes = panes.child(rail.build(dark));

        // 2) the resizer handle (the drag wiring is the host's).
        panes = panes.child(
            col()
                .key("schema-diff-table-list-resizer")
                .w(0.75) // React w-1
                .h_full()
                .hover(k.alpha(k.c.bg_accent, 0.30)), // hover:bg-accent/30
        );

        // 3) the detail panel.
        let mut detail = col()
            .key("schema-diff-detail-panel")
            .min_h(0.0)
            .min_w(0.0)
            .grow(1.0)
            .w_full()
            .fill(k.alpha(k.c.layer_01, 0.30)) // bg-surface-alt/30
            .scroll(ScrollSpec {
                stick_bottom: false,
            });
        if let Some(diff) = self.selected_diff {
            let mut header = layout::full_row("schema-diff-detail-header")
                .center_y()
                .justify_between()
                .gap(6.0) // React gap-2
                .mb(9.0); // React mb-3
            header = header.child(
                k.base_text(diff.table.clone(), type_sm_medium().mono())
                    .key("schema-diff-detail-table"),
            );
            if !self.diffs.is_empty() {
                let copied = self.clipboard_feedback == Some(SchemaDiffClipboardFeedback::Summary);
                let label = if copied {
                    t("common.copied").to_owned()
                } else {
                    t("schemaDiff.copySummary").to_owned()
                };
                let mut copy = Button::new(label)
                    .variant(ButtonVariant::Outline) // React variant="secondary"
                    .control_size(ControlSize::Small) // React size="sm"
                    .icon(&ICON_COPY);
                if let Some(on_copy) = &self.callbacks.on_copy_summary {
                    let on_copy = Rc::clone(on_copy);
                    copy = copy.on_press(move |s: &mut S| on_copy(s));
                }
                header = header.child(copy.build_keyed(&k, "schema-diff-copy-summary"));
            }
            detail = detail.child(
                layout::full_column("schema-diff-detail-body")
                    .padding(12.0) // React p-4
                    .child(header)
                    .child(SchemaDiffPanel::new((*diff).clone()).build(dark)),
            );
        } else {
            detail = detail.child(
                layout::full_column("schema-diff-detail-hint")
                    .grow(1.0)
                    .padding(12.0) // React p-4
                    .center()
                    .child(
                        k.muted_text(t("schemaDiff.selectTableHint").to_owned(), type_sm())
                            .key("schema-diff-detail-hint-text"),
                    ),
            );
        }
        panes = panes.child(detail);
        step.child(panes)
    }

    // ---- plan ------------------------------------------------------------------

    fn plan_step(self, dark: bool) -> El {
        let k = kit(dark);
        let mut step = layout::flexible_column("schema-diff-plan-step")
            .min_h(0.0)
            .grow(1.0)
            .gap(12.0); // React gap-3 (overflow-hidden -> the min-size rule)
                        // The generating splash while the first plan arrives.
        if self.loading && self.review.plan.is_none() {
            step = step.child(
                layout::control_group("schema-diff-plan-generating", 6.0)
                    .child(
                        Spinner::new("schema-diff-plan-spinner")
                            .size(SpinnerSize::Lg)
                            .build(dark),
                    )
                    .child(
                        k.muted_text(t("schemaDiff.generating").to_owned(), type_sm())
                            .key("schema-diff-plan-generating-text"),
                    ),
            );
        }
        // The host's plan-actions slot.
        if let Some(actions) = self.plan_actions {
            step = step.child(actions);
        }
        let panel = self.review.build(dark).border(1.0, k.c.border_base);
        step.child(panel)
    }

    fn deploy_step(self, dark: bool) -> El {
        self.review.build(dark).border(1.0, kit(dark).c.border_base)
    }
}

/// React `text-sm` (14px → 10.5pt).
fn type_sm() -> TextStyle {
    TextStyle::new(10.5, 400.0)
}

/// React `text-sm font-medium` (10.5pt, weight 500).
fn type_sm_medium() -> TextStyle {
    TextStyle::new(10.5, 500.0)
}

/// The shared empty edit for an unwired confirm input (the wizard always
/// owns one; this is the builder's neutral default).
fn empty_edit() -> &'static TextEdit {
    static EMPTY: std::sync::OnceLock<TextEdit> = std::sync::OnceLock::new();
    EMPTY.get_or_init(|| TextEdit::new(String::new()))
}
