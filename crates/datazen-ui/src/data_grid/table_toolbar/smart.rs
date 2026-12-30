use super::{Owner, Toolbar};
use crate::{
    components::ai::nl_filter_input::{
        FilterCondition as PreviewFilter, NlFilterInput, NlFilterInputVm,
    },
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
    parsed: Option<Vec<FilterCondition>>,
    error: Option<String>,
}

impl Smart {
    pub(super) fn expanded(&self) -> bool {
        self.expanded
    }
}

pub(super) fn mount(state: &AppState, owner: &Owner, dark: bool) -> El {
    let k = kit(dark);
    if !state.native_ai_profiles.configured() {
        if let Some(setup) = super::super::view_grid_controls::ai_setup(state, dark) {
            return setup;
        }
    }

    let owner_matches = state.grid.toolbar.owner.as_ref() == Some(owner);
    let empty = Smart::default();
    let smart = if owner_matches {
        &state.grid.toolbar.smart
    } else {
        &empty
    };
    let vm = NlFilterInputVm {
        is_configured: true,
        expanded: smart.expanded,
        input: smart.input.text.clone(),
        is_parsing: smart.waiting.is_some(),
        parsed_filters: smart.parsed.as_ref().map(|filters| {
            filters
                .iter()
                .map(|filter| PreviewFilter {
                    column: filter.column.clone(),
                    operator: filter.operator.as_str().into(),
                    value: filter
                        .value
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_default(),
                })
                .collect()
        }),
        parse_error: smart.error.clone(),
        ..Default::default()
    };
    let expand_owner = owner.clone();
    let parse_owner = owner.clone();
    let clear_owner = owner.clone();
    NlFilterInput::new(&vm)
        .dark(dark)
        .input_edit(&smart.input)
        .on_input_edit(|state: &mut AppState| &mut state.grid.toolbar.smart.input)
        .on_expand(move |state| {
            if Toolbar::bind(state, &expand_owner) {
                state.grid.toolbar.smart.expanded = true;
                state.grid.toolbar.smart.focus = Some("nl-filter-input-field");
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
    let smart = &mut state.grid.toolbar.smart;
    let prompt = smart.input.text.trim();
    if prompt.is_empty() || smart.waiting.is_some() {
        return;
    }
    smart.error = None;
    smart.parsed = None;
    smart.waiting = state
        .desktop
        .begin_native_table_ai_filter(owner.target.clone(), prompt.to_owned(), language)
        .map(|receive| (state.read_generation, receive));
    if smart.waiting.is_none() {
        smart.error = Some("AI filter is unavailable.".into());
    }
}

fn clear(state: &mut AppState, owner: &Owner) {
    if Owner::current(state).as_ref() != Some(owner) {
        return;
    }
    state.grid.toolbar.smart = Smart {
        focus: Some("smart-filter-toggle"),
        ..Default::default()
    };
    if owner.can_apply(state) {
        super::super::filter_sql::apply_toolbar_conditions(state, Vec::new());
    }
}

pub(super) fn poll(state: &mut AppState, owner: &Owner, tx: &mut Tx) -> bool {
    let smart = &mut state.grid.toolbar.smart;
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
    if state.read_generation != generation || !owner.can_apply(state) {
        return true;
    }
    match answer {
        Ok(filters)
            if !filters.is_empty()
                && filters
                    .iter()
                    .all(|filter| state.grid.column_index(&filter.column).is_some()) =>
        {
            state.grid.toolbar.smart.parsed = Some(filters.clone());
            super::super::filter_sql::apply_toolbar_conditions(state, filters);
        }
        Ok(filters) if filters.is_empty() => {
            state.grid.toolbar.smart.error =
                Some("The model did not return a usable filter.".into());
        }
        Ok(_) => {
            state.grid.toolbar.smart.error =
                Some("The model returned a filter for an unavailable column.".into());
        }
        Err(error) => state.grid.toolbar.smart.error = Some(error),
    }
    tx.focus("nl-filter-input-field", tx.by_keys());
    true
}
