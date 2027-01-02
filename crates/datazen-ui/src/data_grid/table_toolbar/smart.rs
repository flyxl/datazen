use super::{Owner, Toolbar};
use crate::{
    components::ai::nl_filter_input::{NlFilterInput, NlFilterInputVm},
    ui::kit::kit,
    AppState,
};
use datazen_ui_api::FilterCondition;
use rune::{El, TextEdit, Tx};
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

type Reply = Result<Vec<FilterCondition>, String>;

#[derive(Default)]
pub(super) struct Smart {
    input: TextEdit,
    expanded: bool,
    focus: Option<&'static str>,
    waiting: Option<(u32, Receiver<Reply>)>,
    parsed_count: Option<usize>,
    error: Option<String>,
}

impl Smart {
    pub(super) fn expanded(&self) -> bool {
        self.expanded
    }
}

pub(super) fn mount(state: &AppState, owner: &Owner, dark: bool) -> El {
    let k = kit(dark);
    if !state.ai.native_ai_profiles.configured() {
        if let Some(setup) = super::super::view_grid_controls::ai_setup(state, dark) {
            return setup;
        }
    }

    let owner_matches = state.table.active.grid.toolbar.owner.as_ref() == Some(owner);
    let empty = Smart::default();
    let smart = if owner_matches {
        &state.table.active.grid.toolbar.smart
    } else {
        &empty
    };
    let vm = NlFilterInputVm {
        is_configured: true,
        expanded: smart.expanded,
        input: &smart.input.text,
        is_parsing: smart.waiting.is_some(),
        parsed_count: smart.parsed_count,
        parse_error: smart.error.as_deref(),
        ..Default::default()
    };
    let expand_owner = owner.clone();
    let parse_owner = owner.clone();
    let clear_owner = owner.clone();
    NlFilterInput::new(&vm)
        .dark(dark)
        .input_edit(&smart.input)
        .on_input_edit(|state: &mut AppState| &mut state.table.active.grid.toolbar.smart.input)
        .on_expand(move |state| {
            if Toolbar::bind(state, &expand_owner) {
                state.table.active.grid.toolbar.smart.expanded = true;
                state.table.active.grid.toolbar.smart.focus = Some("nl-filter-input-field");
            }
        })
        .on_parse(move |state| parse(state, &parse_owner))
        .on_clear(move |state| clear(state, &clear_owner))
        .build(k)
}

fn parse(state: &mut AppState, owner: &Owner) {
    if !owner.can_apply(state) {
        return;
    }
    let language = state.builtin_language();
    let smart = &mut state.table.active.grid.toolbar.smart;
    let prompt = smart.input.text.trim();
    if prompt.is_empty() || smart.waiting.is_some() {
        return;
    }
    smart.error = None;
    smart.parsed_count = None;
    smart.waiting = state
        .desktop
        .begin_native_table_ai_filter(owner.target.clone(), prompt.to_owned(), language)
        .map(|receive| (state.table.read_generation, receive));
    if smart.waiting.is_none() {
        smart.error = Some("AI filter is unavailable.".into());
    }
}

fn clear(state: &mut AppState, owner: &Owner) {
    if Owner::current(state).as_ref() != Some(owner) {
        return;
    }
    state.table.active.grid.toolbar.smart = Smart {
        focus: Some("smart-filter-toggle"),
        ..Default::default()
    };
    if owner.can_apply(state) {
        super::super::filter_sql::apply_toolbar_conditions(state, Vec::new());
    }
}

pub(super) fn poll(state: &mut AppState, owner: &Owner, tx: &mut Tx) -> bool {
    let smart = &mut state.table.active.grid.toolbar.smart;
    if let Some(focus) = smart.focus.take() {
        tx.focus(focus, tx.by_keys());
    }
    let Some((generation, pending)) = smart.waiting.as_ref() else {
        return false;
    };
    let generation = *generation;
    let answer = match pending.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => {
            tx.wake_after(Duration::from_millis(32));
            return false;
        }
        Err(TryRecvError::Disconnected) => Err("AI filter is unavailable.".into()),
    };
    smart.waiting = None;
    if state.table.read_generation != generation || !owner.can_apply(state) {
        return true;
    }
    match answer {
        Ok(filters)
            if !filters.is_empty()
                && filters
                    .iter()
                    .all(|filter| state.table.active.grid.column_index(&filter.column).is_some()) =>
        {
            state.table.active.grid.toolbar.smart.parsed_count = Some(filters.len());
            super::super::filter_sql::apply_toolbar_conditions(state, filters);
        }
        Ok(filters) if filters.is_empty() => {
            state.table.active.grid.toolbar.smart.error =
                Some("The model did not return a usable filter.".into());
        }
        Ok(_) => {
            state.table.active.grid.toolbar.smart.error =
                Some("The model returned a filter for an unavailable column.".into());
        }
        Err(error) => state.table.active.grid.toolbar.smart.error = Some(error),
    }
    tx.focus("nl-filter-input-field", tx.by_keys());
    true
}
