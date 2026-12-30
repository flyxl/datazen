use super::{AppState, Scope, Section, Selection};
use crate::{i18n::t, ui::toggle::Checkbox};
use rune::El;
use rune_kit::Kit;

impl Scope {
    pub(in super::super) fn active(state: &AppState) -> Option<Self> {
        let current = state.settings_content.cleanup.selection;
        let query = state.desktop.supports_native_query_retention();
        let workflow = state.desktop.supports_native_workflow_retention();
        if state.desktop.supports_native_combined_retention()
            && (current == Selection::Both || (!query && !workflow))
        {
            Some(Self::Combined)
        } else if query && (current == Selection::Query || !workflow) {
            Some(Self::Query)
        } else {
            None
        }
    }
}

pub(in super::super) fn has_combined_scope_picker(state: &AppState) -> bool {
    state.desktop.supports_native_combined_retention()
        && (state.desktop.supports_native_query_retention()
            || state.desktop.supports_native_workflow_retention())
}

pub(in super::super) fn workflow_scope_requested(state: &AppState) -> bool {
    !has_combined_scope_picker(state)
        || state.settings_content.cleanup.selection == Selection::Workflow
}

pub(in super::super) fn combined_switch(
    state: &AppState,
    k: &Kit,
    workflow_confirmation: bool,
) -> El {
    let form = Scope::Combined.form(state);
    let epoch = form.epoch;
    let active = Scope::active(state);
    let query = active.is_some();
    let workflow = active == Some(Scope::Combined)
        || state.settings_content.cleanup.selection == Selection::Workflow;
    let locked = form.locked() || workflow_confirmation || Scope::Query.form(state).scope_locked();
    let checkbox = |is_query, label, key, checked| {
        let checkbox = Checkbox::new(key, checked).label(label);
        if locked {
            return checkbox.build(k);
        }
        checkbox
            .on_toggle(move |s: &mut AppState| {
                if s.active != Section::Settings
                    || s.settings_section() != "behavior"
                    || !has_combined_scope_picker(s)
                    || Scope::Combined.form(s).epoch != epoch
                    || Scope::Combined.form(s).locked()
                    || Scope::Query.form(s).scope_locked()
                    || s.settings_content.workflow_retention.pending.is_some()
                {
                    return;
                }
                let (query, workflow) = if is_query {
                    (!query, workflow)
                } else {
                    (query, !workflow)
                };
                if (query && !s.desktop.supports_native_query_retention())
                    || (workflow && !s.desktop.supports_native_workflow_retention())
                {
                    return;
                }
                Scope::Combined.retire(s);
                Scope::Query.retire(s);
                s.settings_content.workflow_retention.retire();
                s.settings_content.cleanup.selection = match (query, workflow) {
                    (true, true) => Selection::Both,
                    (true, false) => Selection::Query,
                    (false, true) => Selection::Workflow,
                    (false, false) => Selection::None,
                };
            })
            .build(k)
    };
    let mut choices = crate::ui::layout::stack("data-cleanup-scope-picker", 8.0);
    if state.desktop.supports_native_query_retention() {
        choices = choices.child(checkbox(
            true,
            t("settings.dataCleanup.scopeQuery"),
            "data-cleanup-scope-query",
            query,
        ));
    }
    if state.desktop.supports_native_workflow_retention() {
        choices = choices.child(checkbox(
            false,
            t("settings.dataCleanup.scopeWorkflow"),
            "data-cleanup-scope-workflow",
            workflow,
        ));
    }
    choices
}

pub(in super::super) fn query_switch(state: &AppState, k: &Kit, workflow_confirmation: bool) -> El {
    let form = Scope::Query.form(state);
    let selected = state.settings_content.cleanup.selection == Selection::Query;
    let epoch = form.epoch;
    let locked = form.scope_locked() || workflow_confirmation;
    let choice = |query, label, key| {
        rune_kit::RadioItem::new(label, selected == query)
            .disabled(locked)
            .on_select(move |s: &mut AppState| {
                if s.active != Section::Settings
                    || s.settings_section() != "behavior"
                    || !s.desktop.supports_native_query_retention()
                    || Scope::Query.form(s).epoch != epoch
                    || Scope::Query.form(s).scope_locked()
                    || s.settings_content.workflow_retention.pending.is_some()
                    || (s.settings_content.cleanup.selection == Selection::Query) == query
                {
                    return;
                }
                Scope::Query.retire(s);
                s.settings_content.workflow_retention.retire();
                s.settings_content.cleanup.selection = if query {
                    Selection::Query
                } else {
                    Selection::None
                };
            })
            .build(k)
            .key(key)
    };
    crate::ui::layout::full_row("data-cleanup-scope-picker")
        .gap(12.0)
        .flex_wrap()
        .child(choice(
            false,
            t("settings.dataCleanup.scopeWorkflow"),
            "data-cleanup-choose-workflow",
        ))
        .child(choice(
            true,
            t("settings.dataCleanup.scopeQuery"),
            "data-cleanup-choose-query",
        ))
}
