use super::super::query_format::owns_visual_query_step_keys;
use crate::state_def::AppState;
use crate::ui::prelude::*;
use crate::views::workflow::editor_action_bar::workflow_editor_action_bar;
use crate::views::workflow::page_model::{
    step_needs_database, WorkflowEditPanel, WorkflowEditorMode, WorkflowPanel,
};
use crate::views::workflow::workflow_form::{compact_save_disabled, WorkflowForm};
use rune::{Color, ScrollSpec};

/// The edit pane — React's mode tabs, the visual form or the yaml document,
/// and the shared bottom action bar (its `saveTestId` slot carries React's
/// page key `workflow-yaml-save`).
pub(super) fn edit_pane(
    state: &AppState,
    edit: &WorkflowEditPanel,
    k: &Kit,
    dark: bool,
    layer: &mut Vec<El>,
) -> El {
    let origin = edit.saved();
    let saved_rules = origin.and_then(|origin| origin.rules.as_ref());
    let readonly = origin.is_some() && saved_rules.is_none();
    let draft = &edit.document.draft;
    let visual = edit.document.mode == WorkflowEditorMode::Visual;
    let mut pane = col().key("workflow-edit-panel").flex_height().child(
        layout::full_row("workflow-editor-mode-tabs")
            .shrink()
            .items_center()
            .gap(4.0)
            .px(12.0)
            .py(6.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
            .child(mode_tab(
                "workflow-mode-visual",
                t("workflows.editor.visual"),
                WorkflowEditorMode::Visual,
                visual,
                !readonly,
                &edit.id,
                k,
            ))
            .child(mode_tab(
                "workflow-mode-yaml",
                t("workflows.editor.yaml"),
                WorkflowEditorMode::Yaml,
                !visual,
                !readonly,
                &edit.id,
                k,
            )),
    );
    if visual {
        pane = pane.child(
            layout::vertical_pane("workflow-edit-visual")
                // The bounded edit pane lends its remaining height to
                // this scroll body, not to a fixed-height form or footer.
                .scroll(ScrollSpec::default())
                .child(
                    WorkflowForm::new(
                        &state.workflow_form_connections,
                        state.workflow_form_slots(),
                    )
                    .editing_id(edit.editing_id())
                    .saved_rules(saved_rules)
                    .native_create(edit.is_native_create())
                    .query_keys(
                        owns_visual_query_step_keys,
                        AppState::workflow_format_key,
                        AppState::workflow_format_field_changed,
                    )
                    .build_into_layer(state, dark, layer),
                ),
        );
    } else if readonly {
        pane = pane.child(
            layout::flexible_column("workflow-edit-yaml-read-only")
                .flex_height()
                .padding(12.0)
                .gap(8.0)
                .child(
                    crate::ui::typography::secondary(
                        k,
                        "This saved definition is available to view, but cannot be safely edited.",
                    )
                    .key("workflow-edit-read-only-notice"),
                )
                .child(
                    layout::flexible_column("workflow-read-only-yaml-scroll")
                        .flex_height()
                        .scroll(ScrollSpec::default())
                        .child(
                            text(edit.document.yaml.doc().to_owned())
                                .key("workflow-read-only-yaml")
                                .fit_width()
                                .color(k.c.text_base)
                                .selectable(true)
                                .wrap_anywhere(),
                        ),
                ),
        );
    } else {
        // The yaml mode's real editor: the document surface T200 mounts
        // over the same editing model (the highlighting, the line-number
        // and lint gutters) — the lite panel's stand-in years are over;
        // the document model itself stays.
        pane = pane.child(
            layout::vertical_pane("workflow-edit-yaml")
                .padding(12.0)
                .child(super::super::workflow_yaml_editor::workflow_yaml_editor(
                    &edit.document.yaml,
                    dark,
                )),
        );
    }
    // React's Save-disabled rule: the visual mode's draft validity (id, name,
    // steps, the multi-db database need); the yaml mode's parse is the
    // command's own.
    let save_disabled = readonly
        || visual
            && (compact_save_disabled(draft)
                || (edit.is_native_create()
                    && draft
                        .steps
                        .iter()
                        .any(|step| step.sql.text.trim().is_empty()))
                || step_needs_database(draft, &state.workflow_form_connections));
    pane.child(workflow_editor_action_bar::<AppState>(
        "workflow-yaml-save",
        save_disabled,
        |state: &mut AppState| state.save_workflow_edit_panel(),
        |state: &mut AppState| state.close_edit_panel(),
        dark,
    ))
}

/// One editor-mode tab (React's `rounded px-2 py-1 text-xs` buttons; the
/// active one accent-tinted).
fn mode_tab(
    key: &'static str,
    label: &str,
    mode: WorkflowEditorMode,
    active: bool,
    enabled: bool,
    owner: &str,
    k: &Kit,
) -> El {
    let owner = owner.to_owned();
    let button = row()
        .key(key)
        .shrink()
        .px(8.0)
        .py(4.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .role("button")
        .label(label.to_owned())
        .focusable(enabled)
        .fill(if active {
            k.alpha(k.c.bg_accent, 0.15)
        } else {
            Color::TRANSPARENT
        })
        .hover(if active {
            k.alpha(k.c.bg_accent, 0.15)
        } else {
            k.c.hover
        })
        .child(
            text(label.to_owned())
                .key(format!("{key}-text"))
                .font(k.ty.text_xsmall)
                .color(if active {
                    k.c.text_accent
                } else {
                    k.c.text_faint
                }),
        );
    if !enabled {
        return button;
    }
    button.on_press(move |state: &mut AppState| state.set_workflow_editor_mode(mode))
        .on_key(move |state: &mut AppState, event, tx| {
            // Rune already presses focused buttons with Space; React's
            // mode buttons also activate with an unmodified Return.
            if event.key != rune::Key::Enter || event.mods != rune::Mods::default()
                || !tx.by_keys() || tx.focused() != Some(key)
                || state.active != crate::Section::Workflows
                || !matches!(state.active_workflow_panel(), Some(WorkflowPanel::Edit(edit)) if edit.id == owner)
            {
                return false;
            }
            if !tx.key_repeat() {
                state.set_workflow_editor_mode(mode);
            }
            true
        })
}
