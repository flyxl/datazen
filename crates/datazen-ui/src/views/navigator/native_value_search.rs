use std::collections::{BTreeSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use datazen_ui_api::{
    native_navigator_objects::{Operation, Pending, Reply, ValueMatch, ValuePredicate},
    NativeStructureTarget, NativeValueSearchScope, TabKind,
};
use rune::{time::Instant, El, Tx};

use super::database_value_search_dialog::{
    self as dialog, LocateIntent, SearchProgress, SearchResult, SearchStatus, SearchTarget,
    StartRequest, TableVm, ValueSearchHostPort, ValueSearchMode, ValueSearchVm,
};
use super::{native_objects, navigator_toolbar::SEARCH_VALUES_KEY};
use crate::{types::Section, AppState};

#[derive(Default)]
pub(crate) struct NativeValueSearch {
    scope: Option<NativeValueSearchScope>,
    vm: ValueSearchVm,
    scan: Option<Scan>,
}

struct Scan {
    targets: VecDeque<SearchTarget>,
    pending: Option<(SearchTarget, Pending)>,
    mode: ValueMatch,
    value: String,
    cell_types: BTreeSet<&'static str>,
    started: Instant,
}

impl AppState {
    pub fn available_navigator_value_search(&self) -> Option<NativeValueSearchScope> {
        if !matches!(self.active, Section::Connections | Section::Workspace)
            || self.connection.native_kv.is_some()
        {
            return None;
        }
        let owner = self
            .connection.navigator_objects
            .current(self)
            .filter(|owner| owner.relation_reads)?;
        let catalog = self.connection.desktop_catalog.as_ref()?;
        let database = self
            .connection.navigator_search_database
            .as_ref()
            .filter(|(session, _)| *session == owner.generation)
            .map(|(_, name)| name.as_str())
            .or_else(|| {
                self.selected_bound_table()
                    .map(|target| target.database.as_str())
            })
            .or(owner.default_database.as_deref())?;
        catalog.databases.iter().find(|db| db.name == database)?;
        Some(NativeValueSearchScope {
            connection_id: owner.connection.clone(),
            database: database.to_owned(),
            session_generation: owner.generation,
        })
    }

    pub fn navigator_value_search_is_current(&self) -> bool {
        self.connection.native_value_search
            .scope
            .as_ref()
            .is_some_and(|scope| self.available_navigator_value_search().as_ref() == Some(scope))
    }

    pub(crate) fn set_navigator_search_database(&mut self, database: &str) {
        if let Some(owner) = self.connection.navigator_objects.current(self) {
            self.connection.navigator_search_database = Some((owner.generation, database.to_owned()));
        }
    }

    pub fn close_navigator_value_search(&mut self) {
        self.connection.native_value_search = NativeValueSearch::default();
    }
}

fn table_targets(state: &AppState, scope: &NativeValueSearchScope) -> Vec<TableVm> {
    let Some(database) = state.connection.desktop_catalog.as_ref().and_then(|catalog| {
        catalog
            .databases
            .iter()
            .find(|db| db.name == scope.database)
    }) else {
        return Vec::new();
    };
    database
        .schemas
        .iter()
        .flat_map(|schema| {
            schema.tables.iter().map(|name| TableVm {
                name: name.clone(),
                schema: Some(schema.name.clone()),
                table_type: "table".into(),
            })
        })
        .collect()
}

pub(crate) fn open(state: &mut AppState, tx: &mut Tx) {
    let Some(scope) = state.available_navigator_value_search() else {
        return;
    };
    let Some(owner) = state.connection.navigator_objects.current(state) else {
        return;
    };
    if state.desktop.native_navigator_objects_attachment().as_ref() != Some(owner) {
        return;
    }
    let vm = ValueSearchVm {
        open: true,
        db_session_id: owner.attachment_token.clone(),
        database: scope.database.clone(),
        driver_type: Some(owner.engine.clone()),
        tables: table_targets(state, &scope),
        ..Default::default()
    };
    state.connection.native_value_search = NativeValueSearch {
        scope: Some(scope),
        vm,
        scan: None,
    };
    tx.focus(
        format!("{}-close", dialog::DIALOG_KEY),
        tx.by_keys() || tx.focus_visible(),
    );
}

fn start(state: &mut AppState, request: StartRequest) {
    if !state.navigator_value_search_is_current()
        || state.connection.native_value_search.scan.is_some()
        || request.value.is_empty()
        || request.targets.is_empty()
    {
        return;
    }
    let vm = &mut state.connection.native_value_search.vm;
    if request.db_session_id != vm.db_session_id || request.database != vm.database {
        return;
    }
    vm.last_run = Some((request.value.clone(), request.mode));
    vm.zero_expanded = false;
    vm.errors_expanded = false;
    vm.progress = Some(SearchProgress {
        status: SearchStatus::Running,
        total: request.targets.len(),
        ..Default::default()
    });
    state.connection.native_value_search.scan = Some(Scan {
        targets: request.targets.into(),
        pending: None,
        mode: mode(request.mode),
        value: request.value,
        cell_types: request.cell_types,
        started: Instant::now(),
    });
    submit_next(state);
}

fn mode(mode: ValueSearchMode) -> ValueMatch {
    match mode {
        ValueSearchMode::Contains => ValueMatch::Contains,
        ValueSearchMode::NotContains => ValueMatch::NotContains,
        ValueSearchMode::Exact => ValueMatch::Exact,
        ValueSearchMode::Prefix => ValueMatch::Prefix,
        ValueSearchMode::Suffix => ValueMatch::Suffix,
    }
}

fn target(
    scope: &NativeValueSearchScope,
    table: &str,
    schema: Option<&str>,
) -> NativeStructureTarget {
    NativeStructureTarget {
        connection: scope.connection_id.clone(),
        session: scope.session_generation,
        database: scope.database.clone(),
        schema: schema.unwrap_or(&scope.database).to_owned(),
        table: table.to_owned(),
    }
}

fn submit_next(state: &mut AppState) -> bool {
    let search = &mut state.connection.native_value_search;
    let (Some(scope), Some(scan), Some(progress)) =
        (&search.scope, &mut search.scan, &mut search.vm.progress)
    else {
        return false;
    };
    if progress.status != SearchStatus::Running || scan.pending.is_some() {
        return false;
    }
    let Some(entry) = scan.targets.pop_front() else {
        progress.status = SearchStatus::Done;
        progress.elapsed_ms = Some(
            scan.started
                .elapsed()
                .as_millis()
                .try_into()
                .unwrap_or(u64::MAX),
        );
        search.scan = None;
        return true;
    };
    progress.current = Some(dialog::target_key(&entry));
    let request = Operation::SearchValues {
        target: target(scope, &entry.table, entry.schema.as_deref()),
        mode: scan.mode,
        value: scan.value.clone(),
        cell_types: scan.cell_types.clone(),
    };
    match native_objects::begin(state, request) {
        Ok(pending) => {
            if let Some(scan) = state.connection.native_value_search.scan.as_mut() {
                scan.pending = Some((entry, pending));
            }
        }
        Err(error) => record(state, entry, Err(error)),
    }
    true
}

fn record(state: &mut AppState, entry: SearchTarget, answer: Result<Reply, String>) {
    let Some(progress) = state.connection.native_value_search.vm.progress.as_mut() else {
        return;
    };
    let (matches, columns, reason) = match answer {
        Ok(Reply::ValueMatches { count, columns }) => (
            Some(count.try_into().unwrap_or(i64::MAX)),
            columns,
            String::new(),
        ),
        Err(reason) => (None, Vec::new(), reason),
        _ => (None, Vec::new(), "The table could not be searched.".into()),
    };
    progress.completed += 1;
    progress.current = None;
    progress.results.push(SearchResult {
        table: entry.table,
        schema: entry.schema,
        matches,
        columns,
        reason,
    });
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if state.connection.native_value_search.scope.is_some()
        && (!state.navigator_value_search_is_current()
            || state.desktop.native_navigator_objects_attachment().as_ref()
                != state.connection.navigator_objects.current(state))
    {
        state.close_navigator_value_search();
        return true;
    }
    let mut changed = false;
    if let Some(scan) = state.connection.native_value_search.scan.as_mut() {
        if let Some(answer) = scan
            .pending
            .as_ref()
            .and_then(|(_, reply)| native_objects::receive(reply))
        {
            if let Some((entry, _)) = scan.pending.take() {
                record(state, entry, answer);
                changed = true;
            }
        }
    }
    changed |= submit_next(state);
    let search = &state.connection.native_value_search;
    if search
        .scan
        .as_ref()
        .is_some_and(|scan| scan.pending.is_some())
        || search
            .vm
            .progress
            .as_ref()
            .is_some_and(|progress| progress.status == SearchStatus::Running)
    {
        tx.wake_after(Duration::from_millis(25));
    }
    changed
}

fn status(state: &mut AppState, next: SearchStatus) {
    if let Some(progress) = state.connection.native_value_search.vm.progress.as_mut() {
        progress.status = next;
        if next == SearchStatus::Cancelled {
            progress.current = None;
            state.connection.native_value_search.scan = None;
        }
    }
}

fn locate(state: &mut AppState, intent: LocateIntent) {
    let Some(scope) = state.connection.native_value_search.scope.as_ref().filter(|scope| {
        scope.database == intent.database && state.navigator_value_search_is_current()
    }) else {
        return;
    };
    let target = target(scope, &intent.table, intent.schema.as_deref());
    let Some(catalog) = &state.connection.desktop_catalog else {
        return;
    };
    if !target.is_present_in(catalog) || intent.columns.is_empty() {
        return;
    }
    let unique = {
        let mut paths = super::port_host::relation_paths(catalog, &target.table);
        paths.next() == Some((target.database.as_str(), target.schema.as_str()))
            && paths.next().is_none()
    };
    let existing = state
        .tabs
        .tabs()
        .iter()
        .find(|tab| {
            tab.kind == TabKind::Table
                && state
                    .table.bound_table_tabs
                    .get(&tab.id)
                    .map_or(unique && tab.title == target.table, |bound| {
                        bound == &target
                    })
        })
        .map(|tab| tab.id);
    if let Some(existing) = existing {
        state.select_tab(existing);
        state.close_navigator_value_search();
    } else {
        let filter = ValuePredicate {
            mode: mode(intent.mode),
            value: intent.value,
            columns: intent.columns,
        };
        if state
            .open_bound_table_tab_with_value_filter(target, Some(filter))
            .is_some()
        {
            state.close_navigator_value_search();
        }
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    dialog::database_value_search_dialog(
        &state.connection.native_value_search.vm,
        dark,
        layer,
        ValueSearchHostPort {
            on_close: Some(Rc::new(|state: &mut AppState, tx: &mut Tx| {
                state.close_navigator_value_search();
                tx.return_focus(SEARCH_VALUES_KEY, tx.by_keys() || tx.focus_visible());
            })),
            on_start: Some(Rc::new(start)),
            on_pause: Some(Rc::new(|state| status(state, SearchStatus::Paused))),
            on_resume: Some(Rc::new(|state| status(state, SearchStatus::Running))),
            on_cancel: Some(Rc::new(|state| status(state, SearchStatus::Cancelled))),
            on_locate: Some(Rc::new(locate)),
            on_mode: Some(Rc::new(|state, mode| {
                state.connection.native_value_search.vm.mode = mode
            })),
            on_scope: Some(Rc::new(|state, scope| {
                state.connection.native_value_search.vm.scope = scope
            })),
            on_type_scope: Some(Rc::new(|state, scope| {
                state.connection.native_value_search.vm.type_scope = scope
            })),
            on_toggle_target: Some(Rc::new(|state, target| {
                if !state.navigator_value_search_is_current() {
                    return;
                }
                let vm = &mut state.connection.native_value_search.vm;
                if !vm.tables.iter().any(|table| {
                    table.table_type == "table" && table.name == target.table && table.schema == target.schema
                }) {
                    return;
                }
                if !vm.selected_keys.remove(&target) {
                    vm.selected_keys.insert(target);
                }
            })),
            on_toggle_summary: Some(Rc::new(|state, errors| {
                let vm = &mut state.connection.native_value_search.vm;
                if errors {
                    vm.errors_expanded = !vm.errors_expanded;
                } else {
                    vm.zero_expanded = !vm.zero_expanded;
                }
            })),
            value_edit: Some(Rc::new(|state| &mut state.connection.native_value_search.vm.value)),
            picker_filter_edit: Some(Rc::new(|state| {
                &mut state.connection.native_value_search.vm.picker_filter
            })),
            select_open: Some(Rc::new(|state, key| {
                state
                    .connection.native_value_search
                    .vm
                    .select_open_values
                    .entry(key.to_owned())
                    .or_default()
            })),
        },
    );
}
