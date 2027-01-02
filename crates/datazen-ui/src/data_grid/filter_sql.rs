use super::freeze::{header_lease, HeaderLease};
use crate::{
    components::filter::filter_sql_preview_dialog::FilterSqlPreviewDialog,
    components::filter_editor::preview_sql_button,
    state_def::AppState,
};
use datazen_ui_api::{AdapterJob, NativeAppliedTablePlan};
use rune::El;
use std::rc::Rc;

pub(crate) fn bind_delivery(state: &mut AppState) {
    state.table.active.grid.filter_sql_owner = if state.table.active.grid.applied_plan.is_some() {
        super::freeze::Owner::loaded(state).map(|o| (o.tab, o.session, state.table.read_generation))
    } else {
        None
    };
}

use datazen_ui_api::{FilterCondition, FilterConnector, FilterOperator};

pub(super) const OPS: &[(&str, FilterOperator)] = &[
    ("filter.contains", FilterOperator::Contains),
    ("filter.eq", FilterOperator::Eq),
    ("filter.gte", FilterOperator::Gte),
    ("filter.lte", FilterOperator::Lte),
    ("filter.gt", FilterOperator::Gt),
    ("filter.lt", FilterOperator::Lt),
    ("filter.ne", FilterOperator::Ne),
    ("filter.like", FilterOperator::Like),
    ("filter.notContains", FilterOperator::NotContains),
    ("filter.startsWith", FilterOperator::StartsWith),
    ("filter.endsWith", FilterOperator::EndsWith),
    ("filter.isNull", FilterOperator::IsNull),
    ("filter.isNotNull", FilterOperator::IsNotNull),
    ("filter.isEmpty", FilterOperator::IsEmpty),
    ("filter.isNotEmpty", FilterOperator::IsNotEmpty),
];

pub(super) fn condition_key(index: usize, control: &str) -> String {
    match index.checked_sub(1) {
        Some(extra) => format!("filter-condition-{control}-{extra}"),
        None if control == "remove" => "filter-condition-remove-first".into(),
        None => format!("filter-condition-{control}"),
    }
}

pub(super) fn editable(s: &AppState, owner: (u32, u32)) -> bool {
    s.table.active.grid.filter_panel_owner == Some(owner)
        && panel_owner(s) == Some(owner)
        && s.table.table_loading.is_none()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Picker {
    Column(usize),
    Operator(usize),
}

pub(super) fn picker(
    s: &AppState,
    owner: (u32, u32),
    kind: Picker,
    layer: &mut Vec<El>,
    k: &rune_kit::Kit,
) -> El {
    use crate::ui::select::Select;
    let (label, options, current, width, field) = match kind {
        Picker::Column(index) => (
            crate::i18n::t("objectSearch.type.column"),
            (0..s.table.active.grid.cols)
                .filter_map(|i| s.table.active.grid.column_name(i).map(str::to_owned))
                .collect::<Vec<_>>(),
            s.table.active.grid.filter_row(index).map(|r| r.column as usize),
            120.0,
            "column",
        ),
        Picker::Operator(index) => (
            crate::i18n::t("dashboard.alertOperator"),
            (0..OPS.len())
                .map(|i| operator_label(i).to_owned())
                .collect(),
            s.table.active.grid.filter_row(index).map(|r| r.operator),
            100.0,
            "operator",
        ),
    };
    let (Picker::Column(index) | Picker::Operator(index)) = kind;
    let key = condition_key(index, field);
    let choices = options;
    let selected = current.and_then(|i| choices.get(i));
    let trigger_key = format!("{key}-trigger");
    let control = Select::new(&key, &choices)
        .label(label)
        .current(selected.map(String::as_str))
        .width(width)
        .disabled(s.table.table_loading.is_some() || choices.is_empty())
        .open(s.table.active.grid.filter_picker == Some(kind) && panel_open(s))
        .on_toggle(move |s: &mut AppState| toggle_picker(s, owner, kind))
        .on_close(move |s: &mut AppState| {
            if panel_owner(s) == Some(owner) && s.table.active.grid.filter_picker == Some(kind) {
                s.table.active.grid.filter_picker = None;
            }
        });
    let result = control
        .on_choose(move |s: &mut AppState, value, tx| {
            if panel_owner(s) != Some(owner) || !panel_open(s) || s.table.active.grid.filter_picker != Some(kind)
            {
                return;
            }
            let Some(chosen) = choices.iter().position(|v| v == value) else {
                return;
            };
            let to_value = s.table.active.grid.filter_row_mut(index).is_some_and(|row| {
                let changed = match kind {
                    Picker::Column(_) => {
                        std::mem::replace(&mut row.column, chosen as u32) != chosen as u32
                    }
                    Picker::Operator(_) => std::mem::replace(&mut row.operator, chosen) != chosen,
                };
                changed && needs_value(row.operator)
            });
            s.table.active.grid.filter_picker = None;
            let focus = if to_value {
                condition_key(index, "value")
            } else {
                format!("{key}-trigger")
            };
            tx.focus(focus, tx.by_keys());
        })
        .build(k, layer);
    crate::ui::dialog::focused_enter(result, trigger_key, move |s, _| {
        toggle_picker(s, owner, kind)
    })
}

fn toggle_picker(s: &mut AppState, owner: (u32, u32), kind: Picker) {
    if editable(s, owner) {
        s.table.active.grid.filter_picker = (s.table.active.grid.filter_picker != Some(kind)).then_some(kind);
    }
}

#[derive(Default)]
pub(super) struct Draft {
    pub column: u32,
    pub operator: usize,
    pub value: rune::TextEdit,
    pub connector: Option<FilterConnector>,
}

impl super::DataGrid {
    fn filter_row(&self, index: usize) -> Option<&Draft> {
        match index.checked_sub(1) {
            None => self.filter_first_present.then_some(&self.filter_first),
            Some(i) => self.filter_extra.get(i),
        }
    }
    fn filter_row_mut(&mut self, index: usize) -> Option<&mut Draft> {
        match index.checked_sub(1) {
            None => self.filter_first_present.then_some(&mut self.filter_first),
            Some(i) => self.filter_extra.get_mut(i),
        }
    }
}

mod foreign_key;

impl AppState {
    pub(crate) fn effective_structured_filter(&self) -> Vec<FilterCondition> {
        self.effective_structured_rows()
            .map(|(row, connector)| {
                let mut row = row.clone();
                row.connector = connector;
                row
            })
            .collect()
    }

    pub(crate) fn effective_structured_rows(
        &self,
    ) -> impl Iterator<Item = (&FilterCondition, Option<FilterConnector>)> {
        self.table.active.structured_filter.iter().enumerate().map(move |(i, row)| {
            (row, (i != 0).then(|| row.connector.unwrap_or(self.table.active.structured_logic)))
        })
    }

    pub(crate) fn clear_structured_filters(&mut self) {
        self.table.active.structured_filter.clear();
        self.table.active.grid.quick_filter_error = None;
        self.table.active.grid.quick_filter_pending_blur = None;
        self.table.active.structured_logic = FilterConnector::And;
        self.table.active.grid.filter_draft_logic = FilterConnector::And;
        self.table.active.grid.filter_mode = crate::components::filter_editor::FilterPanelMode::Structured;
        self.table.active.grid.filter_editor_host.any_column_edit = rune::TextEdit::new(String::new());
        self.table.active.grid.filter_editor_host.raw_where_edit = rune::TextEdit::new(String::new());
    }
}

pub(super) fn has_explicit_logic(s: &AppState) -> bool {
    s.table.active.grid.filter_extra.iter().any(|r| r.connector.is_some())
}

pub(super) fn applied(s: &AppState) -> Vec<FilterCondition> {
    if !s.table.active.structured_filter.is_empty() {
        return s.table.active.structured_filter.clone();
    }
    s.table.active.filter
        .iter()
        .map(|f| FilterCondition {
            column: f.column.clone(),
            operator: FilterOperator::Contains,
            value: Some(f.contains.clone().into()),
            connector: None,
        })
        .collect()
}

pub(super) fn operator_label(index: usize) -> &'static str {
    crate::i18n::t(
        OPS.get(index)
            .map(|(label, _)| *label)
            .unwrap_or("filter.contains"),
    )
}

pub(super) fn needs_value(op_index: usize) -> bool {
    !OPS.get(op_index).is_some_and(|(_, op)| {
        matches!(
            op,
            FilterOperator::IsNull
                | FilterOperator::IsNotNull
                | FilterOperator::IsEmpty
                | FilterOperator::IsNotEmpty
        )
    })
}

pub(super) fn draft_row(s: &AppState, index: usize) -> Result<Option<FilterCondition>, ()> {
    let Some(row) = s.table.active.grid.filter_row(index) else {
        return if index == 0 { Ok(None) } else { Err(()) };
    };
    let (col, op, value) = (row.column, row.operator, row.value.text.as_str());
    let connector = row.connector;
    let text = value.trim();
    let (_, operator) = *OPS.get(op).ok_or(())?;
    let value = if !needs_value(op) {
        None
    } else {
        if text.is_empty() {
            return Ok(None);
        }
        let ty = s
            .table.active.grid
            .column_type(col)
            .unwrap_or_default()
            .to_ascii_uppercase();
        let scalar = matches!(
            operator,
            FilterOperator::Eq
                | FilterOperator::Ne
                | FilterOperator::Gt
                | FilterOperator::Lt
                | FilterOperator::Gte
                | FilterOperator::Lte
        );
        Some(if scalar && ty.contains("INT") {
            serde_json::Value::from(text.parse::<i64>().map_err(|_| ())?)
        } else if scalar
            && ["REAL", "FLOA", "DOUB", "NUM", "DEC"]
                .iter()
                .any(|s| ty.contains(*s))
        {
            serde_json::Value::Number(
                serde_json::Number::from_f64(text.parse::<f64>().map_err(|_| ())?).ok_or(())?,
            )
        } else {
            serde_json::Value::String(text.to_owned())
        })
    };
    let column = s.table.active.grid.column_name(col).ok_or(())?.to_owned();
    Ok(Some(FilterCondition {
        column,
        operator,
        value,
        connector,
    }))
}

pub(super) fn draft(s: &AppState) -> Result<Vec<FilterCondition>, ()> {
    if !s.table.active.grid.filter_first_present {
        return Ok(vec![]);
    }
    let mut rows = Vec::new();
    for i in 0..=s.table.active.grid.filter_extra.len() {
        match draft_row(s, i)? {
            Some(row) => rows.push(row),
            None if s.table.active.grid.filter_extra.is_empty() => (),
            None => return Err(()),
        }
    }
    Ok(rows)
}

pub(super) fn add_row(s: &mut AppState, owner: (u32, u32)) {
    if !editable(s, owner) {
        return;
    }
    if s.table.active.grid.filter_first_present {
        s.table.active.grid.filter_extra.push(Draft::default());
        s.table.active.grid.filter_editing = Some(s.table.active.grid.filter_extra.len());
    } else {
        s.table.active.grid.filter_first_present = true;
        s.table.active.grid.filter_editing = Some(0);
    }
}

pub(super) fn finish_row_edit(
    s: &mut AppState,
    owner: (u32, u32),
    index: usize,
    tx: &mut rune::Tx,
) {
    if !editable(s, owner) || !matches!(draft_row(s, index), Ok(Some(_))) {
        return;
    }
    s.table.active.grid.filter_editing = None;
    tx.focus(format!("filter-chip-{index}-edit"), tx.by_keys());
}

pub(super) fn remove_row(s: &mut AppState, owner: (u32, u32), index: usize) {
    if !editable(s, owner) || !s.table.active.grid.filter_first_present || index > s.table.active.grid.filter_extra.len() {
        return;
    }
    s.table.active.grid.filter_picker = None;
    if index == 0 {
        s.table.active.grid.filter_first_present = !s.table.active.grid.filter_extra.is_empty();
        s.table.active.grid.filter_first = if s.table.active.grid.filter_first_present {
            Draft {
                connector: None,
                ..s.table.active.grid.filter_extra.remove(0)
            }
        } else {
            Draft::default()
        };
    } else {
        s.table.active.grid.filter_extra.remove(index - 1);
    }
    s.table.active.grid.filter_editing = s.table.active.grid.filter_editing.and_then(|current| {
        if current == index {
            None
        } else {
            Some(if current > index {
                current - 1
            } else {
                current
            })
        }
    });
}

pub(super) fn panel_owner(s: &AppState) -> Option<(u32, u32)> {
    super::freeze::Owner::active_read_grid(s).map(|owner| (owner.tab, owner.session))
}

pub(super) fn panel_open(s: &AppState) -> bool {
    panel_owner(s).is_some_and(|owner| s.table.active.grid.filter_panel_owner == Some(owner))
}

pub(super) fn set_panel(s: &mut AppState, owner: (u32, u32), open: bool) {
    if panel_owner(s) != Some(owner) || s.table.table_loading.is_some() {
        return;
    }
    if open && s.table.active.grid.filter_draft_owner != Some(owner) {
        s.table.active.grid.filter_picker = None;
        s.table.active.grid.filter_draft_owner = Some(owner);
        s.table.active.grid.filter_draft_logic = s.table.active.structured_logic;
        let applied = applied(s);
        s.table.active.grid.filter_mode = crate::components::filter_editor::FilterPanelMode::Structured;
        s.table.active.grid.filter_editor_host.any_column_edit = rune::TextEdit::new(String::new());
        s.table.active.grid.filter_editor_host.raw_where_edit = rune::TextEdit::new(String::new());
        install_draft(s, &applied, true);
    }
    s.table.active.grid.filter_panel_owner = open.then_some(owner);
    if !open {
        s.table.active.grid.filter_sql_menu = None;
        s.table.active.grid.filter_picker = None;
    }
}

fn install_draft(s: &mut AppState, applied: &[FilterCondition], seed_empty: bool) {
    let row = |f: &FilterCondition| Draft {
        column: (0..s.table.active.grid.cols)
            .find(|&i| s.table.active.grid.column_name(i) == Some(f.column.as_str()))
            .unwrap_or_default(),
        operator: OPS
            .iter()
            .position(|(_, op)| *op == f.operator)
            .unwrap_or_default(),
        value: rune::TextEdit::new(
            f.value
                .as_ref()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string())
                })
                .unwrap_or_default(),
        ),
        connector: f.connector,
    };
    let extra = applied.iter().skip(1).map(row).collect();
    let first = applied.first().map(row).unwrap_or_default();
    s.table.active.grid.filter_first_present = seed_empty || !applied.is_empty();
    s.table.active.grid.filter_editing = (seed_empty && applied.is_empty()).then_some(0);
    s.table.active.grid.filter_extra = extra;
    s.table.active.grid.filter_first = Draft {
        connector: None,
        ..first
    };
}

pub(super) fn apply_toolbar_conditions(s: &mut AppState, conditions: Vec<FilterCondition>) {
    let logic = conditions
        .get(1)
        .and_then(|condition| condition.connector)
        .unwrap_or(FilterConnector::And);
    if s.table.active.structured_filter == conditions
        && s.table.active.structured_logic == logic
        && s.table.active.filter.is_none()
        && s.selected_bound_value_filter().is_none()
    {
        return;
    }
    install_toolbar_conditions(s, conditions, logic);
    reveal_toolbar_conditions(s);
    s.reload_table_page();
}

pub(super) fn reveal_toolbar_conditions(s: &mut AppState) {
    if !s.table.active.structured_filter.is_empty() {
        if let Some(owner) = panel_owner(s) {
            set_panel(s, owner, true);
        }
    }
}

pub(super) fn install_toolbar_conditions(
    s: &mut AppState,
    conditions: Vec<FilterCondition>,
    logic: FilterConnector,
) {
    if let Some(tab) = s.tabs.selected() {
        s.table.bound_value_filters.remove(&tab.id);
    }
    s.table.active.grid.filter_mode = crate::components::filter_editor::FilterPanelMode::Structured;
    s.table.active.grid.filter_draft_logic = logic;
    s.table.active.grid.filter_picker = None;
    install_draft(s, &conditions, panel_open(s));
    s.table.active.filter = None;
    s.table.active.structured_filter = conditions;
    s.table.active.structured_logic = logic;
    s.table.active.table_page = 0;
}

pub(super) fn any_column_expansion(s: &AppState, text: &str) -> datazen_ui_api::AnyColumnExpansion {
    use datazen_ui_api::{types::ColumnSchema, AnyColumnFilterOptions, ValueSearchTypeGroup};
    let columns = (0..s.table.active.grid.cols)
        .filter_map(|i| {
            s.table.active.grid.column_name(i).map(|name| ColumnSchema {
                name: name.into(),
                data_type: s.table.active.grid.column_type(i).unwrap_or_default().into(),
                ..Default::default()
            })
        })
        .collect::<Vec<_>>();
    datazen_ui_api::expand_any_column_filter(
        &columns,
        text,
        &AnyColumnFilterOptions {
            groups: vec![ValueSearchTypeGroup::Number, ValueSearchTypeGroup::Datetime],
            hints: None,
        },
    )
}

pub(super) fn raw_mode_supported(s: &AppState) -> bool {
    s.selected_bound_table().is_none()
}

pub(super) fn effective_mode(s: &AppState) -> crate::components::filter_editor::FilterPanelMode {
    use crate::components::filter_editor::FilterPanelMode;
    match s.table.active.grid.filter_mode {
        FilterPanelMode::RawSql if !raw_mode_supported(s) => FilterPanelMode::Structured,
        mode => mode,
    }
}

pub(super) fn set_mode(
    s: &mut AppState,
    owner: (u32, u32),
    mode: crate::components::filter_editor::FilterPanelMode,
) {
    use crate::components::filter_editor::FilterPanelMode;
    if !editable(s, owner) || (mode == FilterPanelMode::RawSql && !raw_mode_supported(s)) {
        return;
    }
    s.table.active.grid.filter_picker = None;
    s.table.active.grid.filter_mode = mode;
}

pub(super) fn apply_any_column(s: &mut AppState, owner: (u32, u32), value: &str) {
    use crate::components::filter_editor::FilterPanelMode;
    if !editable(s, owner)
        || s.table.active.grid.filter_mode != FilterPanelMode::AnyColumn
        || value.trim().is_empty()
    {
        return;
    }
    let expansion = any_column_expansion(s, value);
    if expansion.conditions.is_empty() {
        install_draft(s, &[], false);
        s.table.active.filter_editor = rune::TextEdit::new(String::new());
        s.apply_filter();
        return;
    }
    install_draft(s, &expansion.conditions, false);
    s.table.active.grid.filter_draft_logic = FilterConnector::Or;
    s.table.active.filter = None;
    s.table.active.filter_editor = rune::TextEdit::new(String::new());
    s.table.active.structured_filter = expansion.conditions;
    s.table.active.structured_logic = FilterConnector::Or;
    s.table.active.table_page = 0;
    s.reload_table_page();
}

pub(super) fn apply_panel(s: &mut AppState, owner: (u32, u32)) {
    if !editable(s, owner) {
        return;
    }
    let Ok(draft) = draft(s) else {
        return;
    };
    s.table.active.grid.filter_picker = None;
    s.table.active.filter = None;
    s.table.active.filter_editor = rune::TextEdit::new(String::new());
    s.table.active.structured_filter = draft;
    s.table.active.structured_logic = s.table.active.grid.filter_draft_logic;
    s.table.active.table_page = 0;
    s.reload_table_page();
}

fn owned(state: &AppState) -> Option<(HeaderLease, &NativeAppliedTablePlan)> {
    if state.ai.ai_chat_open || !panel_open(state) {
        return None;
    }
    let owner = super::freeze::Owner::current(state)?;
    if state.table.active.grid.filter_sql_owner != Some((owner.tab, owner.session, state.table.read_generation)) {
        return None;
    }
    let (applied, plan) = state.table.active.grid.applied_plan.as_ref()?;
    if state.table.active.filter.as_ref() != applied.as_ref() {
        return None;
    }
    Some((header_lease(state)?, plan))
}

fn bound_lease(state: &AppState) -> Option<HeaderLease> {
    use crate::types::{Section, TableView};
    let (target, _) = state.bound_preview_plan()?;
    if state.ai.ai_chat_open
        || state.active != Section::Workspace
        || state.table.table_view != TableView::Data
        || state.table.active.grid.dirty_cells() != 0
        || state.schema.er_schema.is_some()
        || (state.selected_bound_view() && !panel_open(state))
        || !state.desktop.supports_bound_table_read_preview(target)
    {
        return None;
    }
    super::freeze::make_header_lease(
        state,
        super::freeze::Owner {
            tab: state.tabs.selected()?.id,
            session: target.session,
            connection: &target.connection,
            table: &target.table,
        },
    )
}

fn preview_lease(state: &AppState) -> Option<HeaderLease> {
    if state.selected_bound_table().is_some() {
        bound_lease(state)
    } else {
        owned(state).map(|(lease, _)| lease)
    }
}

fn alive(state: &AppState, lease: HeaderLease, epoch: u64) -> bool {
    state.table.active.grid.filter_sql_menu == Some((lease, epoch)) && preview_lease(state) == Some(lease)
}

pub(crate) fn blocks_grid_keys(state: &AppState) -> bool {
    state
        .table.active.grid
        .filter_sql_menu
        .is_some_and(|(lease, epoch)| alive(state, lease, epoch))
}

pub(crate) fn retire_stale(state: &mut AppState, now: f64) -> bool {
    let mode = effective_mode(state);
    let retired_mode = mode != state.table.active.grid.filter_mode;
    if retired_mode {
        state.table.active.grid.filter_mode = mode;
    }
    if state.table.active.grid.filter_sql_menu.is_some() && !blocks_grid_keys(state) {
        state.table.active.grid.filter_sql_menu = None;
        return true;
    }
    if state
        .table.active.grid
        .filter_sql_copied_until
        .is_some_and(|deadline| now >= deadline)
    {
        state.table.active.grid.filter_sql_copied_until = None;
        return true;
    }
    retired_mode
}

pub(super) fn trigger(state: &AppState, dark: bool) -> Option<El> {
    if let Some(target) = state.selected_bound_table() {
        if !state.desktop.supports_bound_table_read_preview(target) {
            return None;
        }
    } else {
        super::freeze::Owner::current(state)?;
    }
    let lease = preview_lease(state);
    Some(preview_sql_button(
        dark,
        lease.is_none(),
        Rc::new(move |s: &mut AppState| {
            let Some(lease) = lease else { return };
            if preview_lease(s) != Some(lease) {
                return;
            }
            enqueue_preview(s, lease, None, PreviewOpener::Structured);
        }),
    ))
}

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug)]
    pub(super) enum PreviewOpener {
        Structured => "filter-preview-sql",
        RawInput => "raw-where-input",
        RawButton => "raw-where-preview",
    }
    fn key;
}

pub(super) fn preview_raw(
    s: &mut AppState,
    owner: (u32, u32),
    value: String,
    opener: PreviewOpener,
) {
    use crate::components::filter_editor::FilterPanelMode;
    if panel_owner(s) != Some(owner)
        || s.table.active.grid.filter_mode != FilterPanelMode::RawSql
        || !raw_mode_supported(s)
    {
        return;
    }
    let Some((lease, _)) = owned(s) else {
        return;
    };
    let value = value.trim().to_owned();
    if !value.is_empty() {
        enqueue_preview(s, lease, Some(value), opener);
    }
}

fn enqueue_preview(
    s: &mut AppState,
    lease: HeaderLease,
    raw_preview: Option<String>,
    opener: PreviewOpener,
) {
    let raw = raw_preview.is_some();
    s.table.active.grid.filter_sql_copied_until = None;
    s.table.filter_sql_request_id = s.table.filter_sql_request_id.wrapping_add(1);
    let epoch = s.table.filter_sql_request_id;
    let request = if s.selected_bound_table().is_some() {
        let Some((target, plan)) = s.bound_preview_plan().filter(|_| !raw) else {
            return;
        };
        AdapterJob::PreviewTableRead {
            epoch,
            table: target.table.clone(),
            bound: Some(target.clone()),
            page: plan.page,
            page_size: plan.page_size,
            sort: plan.sort.clone(),
            filter: plan.filter.clone(),
            structured: plan.structured.clone(),
            raw_preview: None,
        }
    } else {
        let table = s.table.active.grid.table_label().to_owned();
        AdapterJob::PreviewTableRead {
            epoch,
            bound: None,
            sort: s.manual_sort_for_table(&table).cloned(),
            page_size: s.effective_table_page_size(&table),
            table,
            page: s.table.active.table_page,
            filter: if raw { None } else { s.table.active.filter.clone() },
            structured: if raw {
                vec![]
            } else {
                s.effective_structured_filter()
            },
            raw_preview,
        }
    };
    s.table.active.grid.filter_sql_menu = Some((lease, epoch));
    s.table.active.grid.filter_sql_preview_opener = opener;
    s.table.active.grid.filter_sql_result = match s.desktop.begin_job(request) {
        true => None,
        false => Some(Err(crate::i18n::t("tableData.loadFailed").into())),
    };
}

pub(crate) fn deliver(
    s: &mut AppState,
    epoch: u64,
    result: Result<NativeAppliedTablePlan, String>,
) {
    let Some((lease, active)) = s.table.active.grid.filter_sql_menu else {
        return;
    };
    if s.table.active.grid.filter_sql_result.is_none() && active == epoch && alive(s, lease, epoch) {
        s.table.active.grid.filter_sql_result = Some(result);
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some((lease, epoch)) = state.table.active.grid.filter_sql_menu else {
        return;
    };
    if !alive(state, lease, epoch) {
        return;
    }
    let result = state.table.active.grid.filter_sql_result.as_ref();
    let error = result.and_then(|r| r.as_ref().err()).map(String::as_str);
    let preview = result.and_then(|result| result.as_ref().ok());
    let opener = state.table.active.grid.filter_sql_preview_opener.key();
    FilterSqlPreviewDialog::<AppState>::new()
        .open(true)
        .open_epoch(epoch)
        .preview(preview)
        .error(error)
        .copied(state.table.active.grid.filter_sql_copied_until.is_some())
        .on_copy_tx(move |s, tx| {
            if alive(s, lease, epoch) {
                s.table.active.grid.filter_sql_copied_until = Some(tx.clock() + 1.5);
            }
        })
        .copy_guard(move |s| alive(s, lease, epoch))
        .on_close_tx(move |s, tx| {
            if alive(s, lease, epoch) {
                s.table.active.grid.filter_sql_result = None;
                s.table.active.grid.filter_sql_menu = None;
                tx.focus(opener, tx.by_keys());
            }
        })
        .build(dark, layer);
}
