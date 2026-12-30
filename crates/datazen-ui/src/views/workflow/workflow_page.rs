//! Port of `packages/frontend/src/windows/workflow/WorkflowPage.tsx` (T145;
//! the ledger's older numbering says T147) — the workflow window's page: the
//! family's page-level assembly. It mounts the already-ported family pieces
//! (the visual `WorkflowForm`, the sidebar `WorkflowHistoryList`, the edit
//! pane's shared `WorkflowEditorActionBar`, the step-result utils ladder, the
//! `ChartView` container) and leaves honest seams for everything the migration
//! has not reached. `views/dashboards_workflows.rs`'s lite editor was this
//! page's stand-in; this port swaps it (the module comment there and the
//! `views/workflow/mod.rs` ledger both pointed here).
//!
//! ## React → Rune mapping
//!
//! | React | Rune |
//! |---|---|
//! | `useAiStore` (`workflows`/`workflowsLoading`/`workflowError`) | `AppState::workflow_list` / `workflow_list_loading` / `workflow_store_error`, filled by `fetch_workflow_list` — the host's workflow registry (`host_workflows()`) stands in for `aiCommands.workflowList` |
//! | `panels`/`activePanelId`/`activeStepIndex` `useState`s | `AppState::workflow_panels` / `workflow_active_panel` / `workflow_active_step` |
//! | Run inputs | Declaration and editor pairs owned by each open run panel |
//! | `savedConnections` (connectionCommands.getConnections) | `AppState::workflow_form_connections` — T070's slot, filled by `reload_workflow_connections` (the adapter's `list_connections`) |
//! | the edit panel's `draft`/`yamlText`/`editorMode` | `AppState::workflow_draft` / `workflow_yaml` / `workflow_editor_mode` — one live edit panel's backing (see the seams below) |
//! | `appSettings.workflowStepResultOrder` + `updateSettings` | `AppState::workflow_step_order()` + `toggle_workflow_step_order`, shared with Data Browsing |
//! | `useConfirmDialog()`'s pending `{options, resolve}` | `AppState::workflow_confirm_request` (+ `workflow_confirm_epoch`, each ask a fresh mount) and `answer_workflow_confirm` — the wapps remove pattern |
//! | `useResizable` (256/180/420, `workflow.sidebar`) | `splitter::splitter_handle` over the same bounds and a valid native layout key |
//! | `useEffect` mount (loadSettings/loadConfig/loadWorkflows/getDir/reloadConnections/listeners) | `AppState::select`'s `Section::Workflows` arm — the real halves (list + connections) run, the command seams below stay |
//! | `viewStateRef` unmount snapshot (`workspacePanelStateStore`) | the `AppState` fields simply persist — the section switch cannot drop Rune state, so the round-trip is a no-op of the same observable behaviour (the wapps ruling) |
//! | the `localesReady` gate (`useLocaleDomains(['workflows'])`) | nothing — the zh-CN table is compiled in (`i18n.rs`), so the pack is always ready |
//! | `WindowChromeSlot`/`StatusBar` (the standalone window's chrome) | the app shell's own chrome — the Rune app is single-window and embeds the page, so React's `embedded` branch is the one that applies |
//!
//! ## Honest seams (each belongs to its own later task)
//!
//! - **`WorkflowYamlEditor` (T200; this note's older numbering says T202)**:
//!   the yaml mode's editor is the real port —
//!   [`super::workflow_yaml_editor`] mounts the document surface over
//!   `AppState::workflow_yaml` (the surface the workspace-tabs tests pin)
//!   with the yaml highlighting, the line-number gutter and the lint gutter
//!   ([`super::yaml_mode`]/[`super::yaml_lint`], T265/T244). The mode switch
//!   itself is real in both directions — `draftToYamlObject`+
//!   `YAML.stringify` becomes the lite writer (`views::workflow_yaml`),
//!   `parseWorkflowYaml`+`yamlObjectToDraft` (`lib/workflowYaml.ts`/
//!   `lib/workflowDraftYaml.ts`, T646) becomes the lean parse of exactly
//!   that writer's shape ([`parse_lite_workflow_yaml`]).
//! - **`workflowDraftConvert` (T225)**: the definition ↔ draft conversions are
//!   the lean projection over the host's lite `Workflow { name, steps }` shape
//!   ([`workflow_definition_to_draft`] / [`workflow_draft_to_steps`]) — every
//!   step rides as a query step carrying its text as SQL, and the round trip
//!   preserves it.
//! - **The `aiCommands` workflow surface** (reload/getDir/delete/history):
//!   the adapter carries none of them. The reload press runs the refetch half
//!   it owns; the dir stays empty so React's own conditional hides the
//!   open-dir button; delete/history run their confirm gates and then the
//!   failure branch (`workflow_operation_error` naming the missing use case) —
//!   the success transitions (`workflow_deleted`,
//!   `workflow_history_loaded`) are pinned for the wiring. `workflowSave`
//!   itself is real through the N13 registry surface the lite editor used
//!   (`desktop.save_workflow`, memory port fallback).
//! - **`listenCrossWindow` (`datazen:connections-changed`, T437)**: Rune is
//!   single-window with no event bus; no second window can broadcast the
//!   change, so the listener has nothing to install (the wapps ruling).
//! - **`WorkflowChatPanel` (components/ai, T334's family)**: the ai-create
//!   panel mounts React's pane geometry with an honest sentence — no chat
//!   surface is faked.
//! - **`AddToDashboardDialog` (T018) + `createEmptyDashboard`/`dashboardCommands`**:
//!   the add-to-dashboard press opens the flag React's dialog reads; the
//!   modal layer mounts an honest pending dialog (the chart-frame ruling) —
//!   the dashboard area's port swaps it.
//! - Workflow help opens the published guide in the system browser.
//! - **`showNativeContextMenu` + `buildWorkflowListContextMenuItems` (T646)**:
//!   the list row's secondary press records the seam's trigger
//!   (`workflow_context_menu`: the workflow id and the window point) — the
//!   entries builder and the native host land with T646; the same actions
//!   exist as the row's real edit/delete buttons meanwhile.
//! - **`DataTable` + `ColumnDef` (components/DataTable)**: the family has no
//!   container port yet; the step detail's table branch renders the same lean
//!   table the execution-result panel's preview took (columns + rows, no
//!   virtualisation, no row-height/export chrome) — the container task swaps
//!   it.
//! - **ChartView** uses the shared native pipeline, axis controls, and image export.
//! - **The variables' engine binding**: the run panel's variable inputs are
//!   real state (React's `variables` record as `TextEdit`s); the lite host
//!   runner takes only the workflow name, so the binding is the host engine's
//!   seam (the VM carries no variables yet, so the row renders empty exactly
//!   like React's own empty-variables case).
//!
//! ## Keys
//!
//! | part | key |
//! |---|---|
//! | page root (React's embedded testid) | `workflow-workspace` |
//! | toolbar / reload / create / ai-create / open-dir / docs | `workflow-toolbar`, `workflow-reload`, `workflow-create`, `workflow-ai-create-button` (React testid), `workflow-open-dir`, `workflow-open-docs` |
//! | sidebar / side tabs / splitter | `workflow-sidebar`, `workflow-side-tab-workflows` / `-history`, `splitter:workflow.sidebar` |
//! | feedback / operation error | `workflow-feedback`, `workflow-operation-error` (+ the banner base's `-text`/`-dismiss`) |
//! | list / row / name / scheduled / description | `workflow-list`, `workflow-{id}` (React `key={w.id}`; the memory port's id *is* its name), `-name`, `-scheduled`, `-description` |
//! | row edit / delete | `workflow-{id}-edit` / `-delete` (React's shared `workflow-item-edit` testid, keyed per row for `Runtime::find`) |
//! | list loading / empty | `workflow-list-loading`, `workflow-list-empty` |
//! | panel tabs / tab / label / status / close | `workflow-panel-tabs`, `workflow-tab-{id}`, `-label`, `-status`, `-close` |
//! | variables row / field / execute / add-to-dashboard | `workflow-variables`, `workflow-variable-{name}`, `workflow-execute-button` (React testid), `workflow-add-to-dashboard` (React testid) |
//! | run status / order toggle / steps bar / step tab | `workflow-run-status`, `workflow-step-order-toggle` (both React testids), `workflow-steps`, `workflow-step-{stepId}` |
//! | ai-create pane / edit pane / mode tabs | `workflow-ai-create-panel` (React testid), `workflow-edit-panel`, `workflow-editor-mode-tabs` + `workflow-mode-visual` / `workflow-mode-yaml` (React testids) |
//! | visual form / yaml pane / action bar | the form's own `workflow-form-root`, the lite `yaml-editor`, the bar's `workflow-editor-action-bar` + `workflow-yaml-save` (React's `saveTestId`) |
//! | step detail / sql / error / ai result | `workflow-step-detail`, `-sql`, `-error`, `-ai-result` |
//! | view toggle / table view / chart view | `workflow-step-view-toggle`, `workflow-view-table`, `workflow-view-chart` |
//! | sampled warning / lean table | `workflow-step-sampled-warning`, `workflow-step-table` (+ `-col-<j>`, `-row-<r>`, `-cell-<r>-<j>`) |
//! | select-step / store error / empty hint | `workflow-select-step`, `workflow-store-error`, `workflow-empty-hint` |
//! | confirm dialog (modals layer) | `workflow-confirm-dialog` + `-message` / `-warning` / `-cancel` / `-confirm` |
//! | add-to-dashboard pending dialog | `workflow-add-dashboard-dialog` + `-pending` / `-close` |

use crate::i18n::t;
use crate::icons::ICON_WAND_SPARKLES;
use crate::splitter::{self, SplitAxis};
use crate::state_def::AppState;
use crate::ui::kit::kit;
use crate::ui::layout::Flexible;
use crate::ui::typography;
use crate::ui::typography::KitText;
use crate::views::workflow::step_result_utils::WorkflowExecutionResult;
use rune::tok;
use rune::{col, icon, Color, El};
use rune_kit::Kit;

mod detail;
mod editor;
mod panels;
#[path = "result_csv.rs"]
pub(crate) mod result_csv;
mod sidebar;
mod steps;

pub use super::page_model::*;
use detail::step_detail_view;
use editor::edit_pane;
pub use panels::panel_tab_label;
use panels::{panel_tab_bar, variables_row};
use sidebar::{workflow_sidebar, workflow_toolbar};
use steps::{run_status_row, steps_bar};

/// React's `useResizable` triple (initial 256, min 180, max 420).
const SIDEBAR_WIDTH_DEFAULT: u32 = 256;
const SIDEBAR_WIDTH_MIN: u32 = 180;
const SIDEBAR_WIDTH_MAX: u32 = 420;
/// Native layout settings accept lowercase letters, digits and hyphens.
const SIDEBAR_WIDTH_KEY: &str = "workflow-sidebar-width";
/// Preserve the existing observer/automation key (React called the region
/// `workflow.sidebar` in localStorage). This key is not written to settings.
const SIDEBAR_HANDLE_KEY: &str = "splitter:workflow.sidebar";
/// React's `w-1` on the actual pointer-capture element (1 × 0.25rem).
const SIDEBAR_HANDLE_WIDTH: f32 = 4.0;

/// The workflow page — React's `WorkflowPage` body, branch by branch: the
/// toolbar, the sidebar (the workflows list or the history list, the feedback
/// and operation-error lines), the main column (the panel tab bar, the
/// variables + execute row, the run status and steps bars, the active panel's
/// content) and the dialogs the root modal layer mounts. The confirm dialog
/// and the add-to-dashboard pending dialog live in `views/modals.rs`.
pub fn workflow_page(state: &AppState, theme: tok::Theme, dark: bool, layer: &mut Vec<El>) -> El {
    let _ = theme; // the kit tokens carry the page's paint (the wapps ruling)
    let k = kit(dark);
    let sidebar_w = splitter::splitter_size(state, SIDEBAR_WIDTH_KEY, SIDEBAR_WIDTH_DEFAULT) as f32;
    // Enlarge the actual drag/cursor target, not a spacer beside it. The
    // native shared drag handlers, keyboard actions, and width bounds stay.
    let sidebar_resize = splitter::splitter_handle(
        state,
        SIDEBAR_WIDTH_KEY,
        SplitAxis::Vertical,
        SIDEBAR_WIDTH_MIN,
        SIDEBAR_WIDTH_MAX,
        SIDEBAR_WIDTH_DEFAULT,
    )
    .key(SIDEBAR_HANDLE_KEY)
    .w(SIDEBAR_HANDLE_WIDTH)
    .cursor(rune::Cursor::ResizeColumn)
    .fill(Color::TRANSPARENT)
    .hover(k.c.bg_accent.alpha(0.30));

    // React: `flex h-full flex-col` — the page fills its slot in the shell's
    // page column (the embedded branch's `h-full min-h-0`).
    col()
        .key("workflow-workspace")
        .fill(k.c.page)
        .w_full()
        .flex_height()
        .child(workflow_toolbar(state, k))
        .child(
            crate::ui::layout::full_row("workflow-body")
                .flex_height()
                .child(workflow_sidebar(state, k, dark, sidebar_w, layer))
                .child(sidebar_resize)
                .child(workflow_main(state, k, dark, layer)),
        )
}

// ── the main column ─────────────────────────────────────────────────────────

/// The main column — the panel tab bar, the variables + execute row, the run
/// status and steps bars, and the active panel's content.
fn workflow_main(state: &AppState, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
    let active = state.active_workflow_panel();
    let run = match active {
        Some(WorkflowPanel::Run(run))
            if state
                .workflow_list
                .iter()
                .any(|flow| flow.id == run.workflow_id) =>
        {
            Some(run)
        }
        _ => None,
    };
    let current_result = active.and_then(WorkflowPanel::execution_result);
    let mut main = col().key("workflow-main").flex_height().min_w(0.0);

    if !state.workflow_panels.is_empty() {
        main = main.child(panel_tab_bar(state, k, dark));
    }
    if let Some(run) = run {
        main = main.child(variables_row(state, run, k, dark, layer));
    }
    if let Some(result) = current_result {
        main = main.child(run_status_row(state, result, k));
        main = main.child(steps_bar(state, result, k));
    }
    main.child(panel_content(
        state,
        active,
        run.is_some(),
        current_result,
        k,
        dark,
        layer,
    ))
}

// ── the panel content branches ──────────────────────────────────────────────

/// React's panel-content ladder, order preserved: the ai-create pane, the
/// edit pane, the current step's detail, the select-step sentence, the store
/// error, the empty hint. The selected detail owns the remaining space;
/// the aggregate execution report belongs to the history detail component.
fn panel_content(
    state: &AppState,
    active: Option<&WorkflowPanel>,
    has_current_workflow: bool,
    current_result: Option<&WorkflowExecutionResult>,
    k: &Kit,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let current_step = current_result
        .zip(state.workflow_active_step)
        .and_then(|(result, index)| result.steps.get(index));

    // React's ladder, order preserved: the panes first, then the current
    // step's detail, the select-step sentence, the store's error, and the
    // empty hint (an active panel without a result renders nothing).
    if matches!(active, Some(WorkflowPanel::AiCreate { .. })) {
        ai_create_pane(k)
    } else if let Some(WorkflowPanel::Edit(edit)) = active {
        edit_pane(state, edit, k, dark, layer)
    } else if let Some(step) = current_step {
        step_detail_view(state, step, k, dark, layer)
    } else if current_result.is_some() {
        select_step_sentence(k)
    } else if state.workflow_store_error.is_some() {
        store_error_pane(state, k)
    } else if active.is_some() {
        col().key("workflow-panel-empty").flex_height()
    } else if !has_current_workflow {
        empty_hint_pane(k)
    } else {
        select_step_sentence(k)
    }
}

/// React's `workflows.selectStep` sentence — a panel with a result but no
/// step picked.
fn select_step_sentence(k: &Kit) -> El {
    crate::ui::layout::vertical_pane("workflow-select-step")
        .center()
        .child(
            typography::faint_caption(k, t("workflows.selectStep").to_owned())
                .key("workflow-select-step-text"),
        )
}

/// React's `workflowError` pane (`select-text text-xs text-red-400`).
fn store_error_pane(state: &AppState, k: &Kit) -> El {
    crate::ui::layout::vertical_pane("workflow-store-error")
        .center()
        .px(16.0)
        .child(
            typography::error_caption(k, state.workflow_store_error.clone().unwrap_or_default())
                .key("workflow-store-error-text")
                .selectable(true)
                .wrap_anywhere(),
        )
}

/// React's empty hint — the dim wand over the sentence.
fn empty_hint_pane(k: &Kit) -> El {
    crate::ui::layout::vertical_pane("workflow-empty-hint")
        .center()
        .child(
            col()
                .items_center()
                .child(
                    icon(&ICON_WAND_SPARKLES, 48.0)
                        .key("workflow-empty-hint-icon")
                        .color(k.alpha(k.c.text_faint, 0.2)),
                )
                .child(
                    k.faint_text(t("workflows.emptyHint").to_owned(), k.ty.body)
                        .key("workflow-empty-hint-text")
                        .mt(12.0),
                ),
        )
}

/// The ai-create pane — React's `WorkflowChatPanel` mount with the pane's
/// geometry and an honest sentence (components/ai is the AI panel's family).
fn ai_create_pane(k: &Kit) -> El {
    crate::ui::layout::vertical_pane("workflow-ai-create-panel")
        .center()
        .child(
            typography::faint_caption(
                k,
                "the AI workflow chat panel is not ported yet — components/ai (T334's family) \
                 will render it here"
                    .to_owned(),
            )
            .key("workflow-ai-create-panel-pending")
            .wrap()
            .max_w(420.0),
        )
}

#[cfg(test)]
mod query_step_comment_key_tests;
