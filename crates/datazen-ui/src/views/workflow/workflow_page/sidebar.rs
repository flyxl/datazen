use crate::icons::{
    ICON_ALERT_TRIANGLE, ICON_BOOK_OPEN, ICON_CLOCK, ICON_HISTORY, ICON_PENCIL, ICON_WAND_SPARKLES,
};
use crate::state_def::AppState;
use crate::ui::banner::{Banner, BannerVariant};
use crate::ui::menu::{self, Item};
use crate::ui::prelude::*;
use crate::ui::spinner::{Spinner, SpinnerSize};
use crate::views::workflow::history_section::{HistoryListSlots, WorkflowHistoryList};
use crate::views::workflow::page_model::{
    WorkflowListItem, WorkflowRowMenuAction, WorkflowSideTab,
};
use rune::{el, Color, PointerPress, ScrollSpec};
use std::rc::Rc;

/// The toolbar's `border-b border-edge px-3 py-2` (the embedded branch).
const TOOLBAR_PAD_X: f32 = 12.0;
const TOOLBAR_PAD_Y: f32 = 8.0;
/// The toolbar button's `h-6 w-6 !px-0` with the `h-3 w-3` glyph.
const TOOLBAR_BUTTON: f32 = 24.0;
const TOOLBAR_ICON: f32 = 12.0;
const SIDE_TAB_HEIGHT: f32 = 32.0; // text-xs (16px line-height) + py-2
const SIDE_TAB_UNDERLINE: f32 = 2.0;

// ── the toolbar ──────────────────────────────────────────────────────────────

/// React's `workflowToolbar` (the embedded branch: `border-b px-3 py-2`) —
/// reload, create, ai-create, the open-dir button (rendered only while the
/// dir seam has a value — React's own `workflowsDir &&` conditional) and the
/// docs button.
pub(super) fn workflow_toolbar(state: &AppState, k: &Kit) -> El {
    let mut toolbar = layout::full_row("workflow-toolbar")
        .shrink()
        .items_center()
        .gap(4.0)
        .px(TOOLBAR_PAD_X)
        .py(TOOLBAR_PAD_Y)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .border_layout()
        .child(toolbar_icon_button(
            "workflow-reload",
            t("workflows.reload"),
            &crate::icons::ICON_REFRESH,
            |state: &mut AppState, _| state.reload_workflows(),
            k,
        ));
    if !state.desktop.workflow_read_only() {
        toolbar = toolbar.child(toolbar_icon_button(
            "workflow-create",
            t("workflows.create"),
            &crate::icons::ICON_PLUS,
            |state: &mut AppState, _| state.open_workflow_edit_panel(None),
            k,
        ))
        .child(toolbar_icon_button(
            "workflow-ai-create-button",
            t("workflows.aiCreate.title"),
            &crate::icons::ICON_SPARKLES,
            |state: &mut AppState, _| state.open_workflow_ai_create_panel(),
            k,
        ));
    }
    if state
        .workflow_dir
        .as_deref()
        .is_some_and(|dir| !dir.is_empty())
    {
        toolbar = toolbar.child(toolbar_icon_button(
            "workflow-open-dir",
            t("workflows.openDir"),
            &crate::icons::ICON_FOLDER_OPEN,
            |state: &mut AppState, _| state.open_workflow_dir(),
            k,
        ));
    }
    toolbar.child(toolbar_icon_button(
        "workflow-open-docs",
        t("docs.openWorkflowHelp"),
        &ICON_BOOK_OPEN,
        |state: &mut AppState, tx| state.open_workflow_docs(tx),
        k,
    ))
}

/// One icon-only toolbar button (React's `h-6 w-6 !px-0` secondary buttons
/// with the `h-3 w-3` glyph and a `title` tooltip) — the chart view's export
/// button shape: an `El` row with the button role, the tooltip as the label,
/// and the kit's hover overlay.
fn toolbar_icon_button(
    key: &'static str,
    tooltip: &str,
    glyph: &'static rune::Icon,
    on_press: impl Fn(&mut AppState, &mut rune::Tx) + 'static,
    k: &Kit,
) -> El {
    crate::ui::button::hinted_action(key, tooltip.to_owned())
        .size(TOOLBAR_BUTTON, TOOLBAR_BUTTON)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(k.c.hover)
        .child(icon(glyph, TOOLBAR_ICON).color(k.c.text_muted))
        .on_press(on_press)
}

// ── the sidebar ──────────────────────────────────────────────────────────────

/// The left sidebar — the two side tabs (React's underline indicators), the
/// feedback line, the operation error banner (the `ErrorBanner` port's strip
/// variant — its first production consumer), and the workflows list or the
/// history list below.
pub(super) fn workflow_sidebar(
    state: &AppState,
    k: &Kit,
    dark: bool,
    width: f32,
    layer: &mut Vec<El>,
) -> El {
    let mut sidebar = col()
        .key("workflow-sidebar")
        .w(width)
        .shrink()
        .min_h(0.0)
        .fill(k.c.surface_weak)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        .border_layout()
        .child(side_tab_header(state, k));

    // Preserve legacy text feedback. A native saved edit instead carries its
    // actual outcome until this view has the correct rendering language.
    let feedback = if !state.workflow_feedback.is_empty() {
        Some((
            state.workflow_feedback.as_str(),
            state.workflow_feedback.starts_with("Error"),
        ))
    } else {
        state.saved_edit_feedback.map(|outcome| {
            use datazen_ui_api::native_workflow_edit::Error::*;
            let key = match outcome {
                Ok(()) => "workflows.saved",
                Err(Unsupported) => "workflows.nativeEdit.unsupported",
                Err(Missing) => "workflows.nativeEdit.missing",
                Err(DuplicateId) => "workflows.nativeCreate.duplicateId",
                Err(Changed) => "workflows.nativeEdit.changed",
                Err(Invalid) => "workflows.nativeEdit.invalid",
                Err(Dependency) => "workflows.nativeEdit.dependency",
                Err(Unavailable) => "workflows.nativeEdit.unavailable",
            };
            (t(key), outcome.is_err())
        })
    };
    if let Some((message, is_error)) = feedback {
        let ink = if is_error {
            k.c.danger.fg
        } else {
            k.c.success.fg
        };
        sidebar = sidebar.child(
            styled_text(message.to_owned(), k.ty.text_xsmall, ink)
                .key("workflow-feedback")
                .px(12.0)
                .py(4.0)
                .wrap(),
        );
    }

    // React: the `ErrorBanner variant="strip"` with the alert glyph and the
    // dismiss control (`common.close`).
    if let Some(error) = state
        .workflow_operation_error
        .as_ref()
        .or(state.workflow_step_order_error.as_ref())
    {
        let banner = Banner::new("workflow-operation-error", error.clone())
            .variant(BannerVariant::Strip)
            .icon(
                icon(&ICON_ALERT_TRIANGLE, 14.0)
                    .key("workflow-operation-error-icon")
                    .color(k.c.danger.fg)
                    .shrink(),
            )
            .on_dismiss(t("common.close"), |state: &mut AppState| {
                if state.workflow_operation_error.is_some() {
                    state.dismiss_workflow_operation_error();
                } else {
                    state.workflow_step_order_error = None;
                }
            })
            .build(k);
        sidebar.extend_children(banner);
    }

    if state.desktop.workflow_read_only() {
        sidebar = sidebar.child(typography::faint_caption(k, t("workflows.inventoryReadOnly").to_owned())
            .key("workflow-inventory-readonly-hint").wrap().px(8.0));
    }
    // React: `flex-1 overflow-y-auto` — the list scrolls its own column.
    let history_active = state.workflow_side_tab == WorkflowSideTab::History;
    if history_active && state.workflow_history_loading() {
        sidebar = sidebar.child(typography::faint_caption(k, t("workflows.loading").to_owned())
            .key("workflow-history-loading").role("status").padding(8.0));
    }
    let list = if history_active && state.workflow_history_loading() && state.workflow_history_items.is_empty() {
        el().key("workflow-history-pending-list")
    } else if history_active && state.workflow_history_read.failed {
        // The error banner above is authoritative; no false empty-history text.
        el().key("workflow-history-unavailable")
    } else if history_active {
        WorkflowHistoryList::<AppState>::new(
            &state.workflow_history_items,
            HistoryListSlots {
                view: |state, id, name| state.open_workflow_history_detail(&id, &name),
                clear: |state| state.ask_workflow_history_clear(),
            },
        )
        .show_clear(!state.desktop.workflow_read_only())
        .build(dark)
    } else {
        workflow_sidebar_list(state, k, dark, layer)
    };
    sidebar.child(
        layout::vertical_pane("workflow-sidebar-scroll")
            .scroll(ScrollSpec::default())
            .child(list),
    )
}

/// The side tab header — React's two `flex-1` tab buttons with the history
/// icon and the accent underline on the active one.
fn side_tab_header(state: &AppState, k: &Kit) -> El {
    layout::full_row("workflow-side-tabs")
        .shrink()
        // The interactive buttons themselves split the complete inner width.
        // Growing a button in an intrinsic-width wrapper left a dead region.
        .equal_columns(2)
        .child(side_tab_button(
            "workflow-side-tab-workflows",
            t("nav.workflow"),
            None,
            state.workflow_side_tab == WorkflowSideTab::Workflows,
            |state: &mut AppState| state.set_workflow_side_tab(WorkflowSideTab::Workflows),
            k,
        ))
        .child(side_tab_button(
            "workflow-side-tab-history",
            t("workflows.history.title"),
            Some(&ICON_HISTORY),
            state.workflow_side_tab == WorkflowSideTab::History,
            |state: &mut AppState| state.set_workflow_side_tab(WorkflowSideTab::History),
            k,
        ).disabled(!state.desktop.supports_workflow_history_read()))
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .border_layout()
}

/// One full-width sidebar tab; the two-pixel selection indicator is an
/// overlay inside the hit area, not a separate row that changes its height.
fn side_tab_button(
    key: &'static str,
    label: &str,
    glyph: Option<&'static rune::Icon>,
    active: bool,
    on_press: impl Fn(&mut AppState) + 'static,
    k: &Kit,
) -> El {
    let ink = if active {
        k.c.text_base
    } else {
        k.c.text_faint
    };
    let tab_type = TextStyle::new(12.0, if active { 500.0 } else { 400.0 }).lh(16.0);
    let mut button = layout::flexible_row(key)
        .h(SIDE_TAB_HEIGHT)
        .px(12.0)
        .center()
        .gap(4.0)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .on_press(on_press);
    if !active {
        button = button.hover_group();
    }
    if let Some(glyph) = glyph {
        let glyph = icon(glyph, 12.0).color(ink).a11y_hidden();
        button = button.child(if active {
            glyph
        } else {
            glyph.group_color(k.c.text_base)
        });
    }
    let label = styled_text(label.to_owned(), tab_type, ink)
        .key(format!("{key}-text"))
        .min_w(0.0)
        .truncate();
    button
        .child(if active {
            label
        } else {
            label.group_color(k.c.text_base)
        })
        .child(
            el().key(format!("{key}-underline"))
                .pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(SIDE_TAB_UNDERLINE)
                .fill(if active {
                    k.c.bg_accent
                } else {
                    Color::TRANSPARENT
                })
                .a11y_hidden(),
        )
}

/// React's `WorkflowSidebarList` — the loading spinner, the workflow rows
/// (wand glyph, name + scheduled clock + description, the hover edit/delete
/// affordances, the secondary-press context-menu seam) and the empty
/// sentence.
fn workflow_sidebar_list(state: &AppState, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
    if state.workflow_list_loading {
        return layout::full_row("workflow-list-loading")
            .shrink()
            .py(32.0)
            .center_y()
            .justify_center()
            .gap(4.0)
            .child(
                Spinner::new("workflow-list-loading-spinner")
                    .size(SpinnerSize::Lg)
                    .build(dark),
            )
            .child(
                typography::faint_caption(k, t("workflows.loading").to_owned())
                    .key("workflow-list-loading-text"),
            );
    }
    let active_run = state.active_workflow_run_panel();
    let mut list = layout::full_column("workflow-list").shrink().padding(6.0);
    for (ordinal, workflow) in state.workflow_list.iter().enumerate() {
        let active = active_run
            .as_ref()
            .is_some_and(|run| run.workflow_id == workflow.id);
        list = list.child(workflow_row(state, workflow, ordinal, active, k, layer));
    }
    if state.workflow_list.is_empty()
        && !(state.desktop.workflow_read_only() && state.workflow_store_error.is_some())
    {
        list = list.child(
            layout::full_column("workflow-list-empty")
                .shrink()
                .py(24.0)
                .child(
                    typography::faint_caption(k, t("workflows.noWorkflows").to_owned())
                        .key("workflow-list-empty-text")
                        .w_full()
                        .align(rune::Align::Center),
                ),
        );
    }
    list
}

/// One workflow row (React's `group flex items-center gap-2 rounded-md px-3
/// py-2` row): the wand glyph, the name (with the scheduled clock) and
/// description, and the edit/delete affordances React reveals on hover (the
/// `hidden group-hover:flex` reveal is a DOM trick — the port keeps them
/// visible, the history-section ruling). The row's secondary press records
/// the context-menu seam's trigger.
fn workflow_row(
    state: &AppState,
    workflow: &WorkflowListItem,
    ordinal: usize,
    active: bool,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let id = workflow.id.clone();
    // Render identity is not the legacy title used by callbacks. Put saved
    // IDs under a different prefix and encode them without path separators.
    let saved_key = workflow.saved_id.as_ref().map(|id| {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut encoded = String::with_capacity(id.len() * 2);
        for byte in id.bytes() {
            encoded.push(HEX[usize::from(byte >> 4)] as char);
            encoded.push(HEX[usize::from(byte & 15)] as char);
        }
        encoded
    });
    let (row_widget_key, context_widget_key) = match saved_key {
        Some(saved) => (
            format!("saved-workflow-{saved}"),
            format!("saved-workflow-context-{saved}"),
        ),
        None => (
            format!("workflow-{}", workflow.id),
            format!("workflow-context-{}", workflow.id),
        ),
    };
    let row_el = layout::full_row(row_widget_key.clone())
        .shrink()
        .items_center()
        .gap(8.0)
        .radius(k.radius.md)
        .px(12.0)
        .py(8.0)
        .focusable(true)
        .role("button")
        .label(workflow.name.clone())
        // React: active `bg-accent/10 text-accent`, else the raised hover.
        .fill(if active {
            k.alpha(k.c.bg_accent, 0.1)
        } else {
            Color::TRANSPARENT
        })
        .hover(if active {
            k.alpha(k.c.bg_accent, 0.1)
        } else {
            k.alpha(k.c.layer_02, 0.5)
        })
        .on_press({
            let rows = Rc::downgrade(&state.workflow_list);
            move |state: &mut AppState| state.select_rendered_workflow_row(&rows, ordinal)
        })
        .on_secondary_press(
            move |state: &mut AppState, point: PointerPress, _: &mut rune::Tx| {
                state.open_workflow_context_menu(&id, point);
            },
        );

    let mut name_row = row().items_center().gap(4.0);
    name_row = name_row.child(
        text(workflow.name.clone())
            .key(format!("{row_widget_key}-name"))
            .font(k.ty.text_xsmall_medium)
            .color(if active {
                k.c.text_accent
            } else {
                k.c.text_base
            })
            .fit_width()
            .shrink()
            .truncate(),
    );
    name_row.push_if(workflow.scheduled, || {
        icon(&ICON_CLOCK, 12.0)
            .key(format!("{row_widget_key}-scheduled"))
            .color(k.c.text_accent)
            .shrink()
    });
    let mut body = layout::split_column(format!("{row_widget_key}-body"))
        .shrink()
        .child(name_row);
    if let Some(description) = workflow.description.as_deref().filter(|d| !d.is_empty()) {
        body = body.child(
            text(description.to_owned())
                .key(format!("{row_widget_key}-description"))
                .font(TextStyle {
                    size: 10.0,
                    line_height: 13.0,
                    ..k.ty.text_xsmall
                })
                .color(k.c.text_faint)
                .fit_width()
                .shrink()
                .truncate(),
        );
    }

    let ink = if active {
        k.c.text_accent
    } else {
        k.c.text_base
    };
    let mut trigger = row_el
        .child(icon(&ICON_WAND_SPARKLES, 14.0).color(ink).shrink())
        .child(body);
    if !state.desktop.workflow_read_only() {
        trigger = trigger.child(row_action_button(
            &row_widget_key,
            "edit",
            t("workflows.edit"),
            &ICON_PENCIL,
            k.c.text_muted,
            {
                let id = workflow.id.clone();
                let saved_id = workflow.saved_id.clone();
                move |state: &mut AppState| {
                    if let Some(saved_id) = saved_id.as_deref() {
                        state.edit_saved_workflow_from_list(saved_id);
                    } else {
                        state.edit_workflow_from_list(&id);
                    }
                }
            },
            k,
        ))
        .child(row_action_button(
            &row_widget_key,
            "delete",
            t("workflows.delete"),
            &crate::icons::ICON_TRASH,
            k.c.danger.fg,
            {
                let row_key = workflow.id.clone();
                let saved_id = workflow.saved_id.clone();
                move |state: &mut AppState| {
                    state.ask_workflow_row_delete(&row_key, saved_id.as_deref())
                }
            },
            k,
        ));
    }
    let request = state
        .workflow_context_menu
        .as_ref()
        .filter(|request| request.workflow_id == workflow.id);
    let point = request.map(|request| PointerPress {
        x: request.point.0,
        y: request.point.1,
    });
    let lease = request.map(|request| request.lease.clone());
    let item = |label: &str, action: WorkflowRowMenuAction| {
        let row_id = workflow.id.clone();
        let select_lease = lease.clone();
        Item::<AppState>::new(label.to_owned()).on_select_tx(move |state, tx| {
            if let Some(lease) = &select_lease {
                state.choose_workflow_context_action(&row_id, lease, action, tx);
            }
        })
    };
    menu::context_menu(context_widget_key, trigger, point)
        .item(item(t("workflows.open"), WorkflowRowMenuAction::Open))
        .item(
            item(t("workflows.delete"), WorkflowRowMenuAction::Delete)
                .danger(true)
                .disabled(state.desktop.workflow_read_only() || request.is_none_or(|request| request.saved_id.is_none())),
        )
        .item(item(t("common.copyName"), WorkflowRowMenuAction::CopyName))
        .on_close(move |state: &mut AppState| {
            if let Some(lease) = &lease {
                state.dismiss_workflow_context_menu(lease);
            }
        })
        .close_on_select(false)
        .build(k, layer)
        .w_full()
}

/// One hover affordance button (React's `p-0.5 rounded` icon buttons; React's
/// shared `workflow-item-edit` testid becomes the per-row key —
/// `Runtime::find` needs unique keys to reach the second row's button).
fn row_action_button(
    row_widget_key: &str,
    action: &str,
    tooltip: &str,
    glyph: &'static rune::Icon,
    ink: Color,
    on_press: impl Fn(&mut AppState) + 'static,
    k: &Kit,
) -> El {
    crate::ui::button::hinted_action(format!("{row_widget_key}-{action}"), tooltip.to_owned())
        .shrink()
        .padding(2.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(k.c.hover)
        .child(icon(glyph, 12.0).color(ink))
        .on_press(move |state: &mut AppState| on_press(state))
}
