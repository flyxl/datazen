//! Preview a fresh SQLite read using the accepted table shape, never an editable draft.
use super::freeze::{header_lease, HeaderLease};
use crate::{
    components::filter::filter_sql_preview_dialog::{
        CountStrategy, FilterSqlPreviewDialog, TableReadPreviewSql,
    },
    components::filter_editor::preview_sql_button,
    state_def::AppState,
};
use datazen_ui_api::{AdapterJob, NativeAppliedTablePlan, NativeTablePlanCount};
use rune::El;
use std::rc::Rc;

/// The plan belongs to the delivered page, not just a page with matching
/// filter text. Store that provenance at delivery, never lazily on click.
pub(crate) fn bind_delivery(state: &mut AppState) {
    state.grid.filter_sql_owner = if state.grid.applied_plan.is_some() {
        super::freeze::Owner::loaded(state).map(|o| (o.tab, o.session, state.read_generation))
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Picker {
    Column(Option<usize>),
    Operator(Option<usize>),
}

pub(super) fn picker(
    s: &AppState,
    owner: (u32, u32),
    kind: Picker,
    layer: &mut Vec<El>,
    k: &rune_kit::Kit,
) -> El {
    use crate::ui::select::Select;
    let (key, label, options, selected, width) = match kind {
        Picker::Column(index) => {
            let options = (0..s.grid.cols)
                .filter_map(|i| s.grid.column_name(i).map(str::to_owned))
                .collect::<Vec<_>>();
            let current = index
                .and_then(|i| s.grid.filter_extra.get(i).map(|r| r.column))
                .unwrap_or(s.grid.filter_panel_column);
            let selected = options.get(current as usize).cloned();
            let key = index.map_or_else(
                || "filter-condition-column".into(),
                |i| format!("filter-condition-column-{i}"),
            );
            (
                key,
                crate::i18n::t("objectSearch.type.column"),
                options,
                selected,
                120.0,
            )
        }
        Picker::Operator(index) => {
            let options = (0..OPS.len())
                .map(|index| operator_label(index).to_owned())
                .collect::<Vec<_>>();
            let current = index
                .and_then(|i| s.grid.filter_extra.get(i).map(|r| r.operator))
                .unwrap_or(s.grid.filter_panel_operator);
            let selected = options.get(current).cloned();
            let key = index.map_or_else(
                || "filter-condition-operator".into(),
                |i| format!("filter-condition-operator-{i}"),
            );
            (
                key,
                crate::i18n::t("dashboard.alertOperator"),
                options,
                selected,
                100.0,
            )
        }
    };
    let choices = options.clone();
    let trigger_key = format!("{key}-trigger");
    let result = Select::new(&key, &options)
        .label(label)
        .current(selected.as_deref())
        .width(width)
        .disabled(s.table_loading.is_some() || options.is_empty())
        .open(s.grid.filter_picker == Some(kind) && panel_open(s))
        .on_toggle(move |s: &mut AppState| toggle_picker(s, owner, kind))
        .on_close(move |s: &mut AppState| {
            if panel_owner(s) == Some(owner) && s.grid.filter_picker == Some(kind) {
                s.grid.filter_picker = None;
            }
        })
        .on_choose(move |s: &mut AppState, value, tx| {
            if panel_owner(s) != Some(owner) || !panel_open(s) || s.grid.filter_picker != Some(kind)
            {
                return;
            }
            let Some(index) = choices.iter().position(|v| v == value) else {
                return;
            };
            let to_value = match kind {
                Picker::Column(None) => {
                    let changed = s.grid.filter_panel_column != index as u32;
                    s.grid.filter_panel_column = index as u32;
                    changed && needs_value(s.grid.filter_panel_operator)
                }
                Picker::Operator(None) => {
                    let changed = s.grid.filter_panel_operator != index;
                    s.grid.filter_panel_operator = index;
                    changed && needs_value(index)
                }
                Picker::Column(Some(i)) => s.grid.filter_extra.get_mut(i).is_some_and(|row| {
                    let changed = row.column != index as u32;
                    row.column = index as u32;
                    changed && needs_value(row.operator)
                }),
                Picker::Operator(Some(i)) => s.grid.filter_extra.get_mut(i).is_some_and(|row| {
                    let changed = row.operator != index;
                    row.operator = index;
                    changed && needs_value(index)
                }),
            };
            s.grid.filter_picker = None;
            let focus = if to_value {
                match kind {
                    Picker::Column(Some(i)) | Picker::Operator(Some(i)) => {
                        format!("filter-condition-value-{i}")
                    }
                    _ => "filter-condition-value".into(),
                }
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
    if panel_owner(s) == Some(owner) && panel_open(s) && s.table_loading.is_none() {
        s.grid.filter_picker = (s.grid.filter_picker != Some(kind)).then_some(kind);
    }
}

pub(super) struct Draft {
    pub column: u32,
    pub operator: usize,
    pub value: rune::TextEdit,
    pub connector: Option<FilterConnector>,
}
impl Draft {
    pub(super) fn new() -> Self {
        Self {
            column: 0,
            operator: 0,
            value: rune::TextEdit::new(String::new()),
            connector: None,
        }
    }
}

impl AppState {
    pub(crate) fn native_foreign_key_filters(
        &self,
        key: &datazen_ui_api::ForeignKeySpec,
    ) -> Option<
        Result<
            (
                datazen_ui_api::NativeStructureTarget,
                bool,
                Vec<FilterCondition>,
            ),
            &'static str,
        >,
    > {
        let connection = self.desktop_connection.as_deref()?;
        let profile = self
            .desktop_connections
            .as_ref()?
            .iter()
            .find(|profile| profile.id == connection)?;
        if !matches!(profile.engine.as_str(), "sqlite" | "postgresql" | "mysql") {
            return None;
        }
        let result = (|| {
            let unavailable = "The referenced row cannot be matched from the current table page.";
            let tab = self.tabs.selected().ok_or(unavailable)?;
            let session = self
                .navigator_value_search_session_generation
                .ok_or(unavailable)?;
            let bound = self.selected_bound_table();
            if self.active != crate::types::Section::Workspace
                || self.table_view != crate::types::TableView::Data
                || tab.kind != datazen_ui_api::TabKind::Table
                || tab.title != self.grid.table_label()
                || bound.is_some_and(|owner| !self.bound_structure_is_current(owner))
                || self.connect_loading.is_some()
                || self.table_read_error.is_some()
                || self.table_loading.is_some()
                || self.grid.editing
                || self.grid.dirty_cells() != 0
                || !self.grid.has_page()
                || key.columns.is_empty()
                || key.columns.len() != key.target_columns.len()
            {
                return Err(unavailable);
            }
            let catalog = self.desktop_catalog.as_ref().ok_or(unavailable)?;
            let (database, schema, table, scoped) = foreign_key_table(
                catalog,
                &profile.engine,
                &tab.title,
                bound,
                &key.target_table,
            )
            .ok_or("The referenced table is unavailable or ambiguous.")?;
            let filters = key
                .columns
                .iter()
                .zip(&key.target_columns)
                .map(|(source, target)| {
                    let column = (0..self.grid.cols)
                        .find(|column| self.grid.column_name(*column) == Some(source.as_str()))
                        .ok_or(unavailable)?;
                    let value = foreign_key_value(&self.grid, self.grid.focus().0, column)
                        .ok_or("The foreign key contains a NULL, edited, or unsupported value.")?;
                    Ok(FilterCondition {
                        column: target.clone(),
                        operator: FilterOperator::Eq,
                        value: Some(value),
                        connector: Some(FilterConnector::And),
                    })
                })
                .collect::<Result<Vec<_>, &'static str>>()?;
            Ok((
                datazen_ui_api::NativeStructureTarget {
                    connection: connection.to_owned(),
                    session,
                    database: database.to_owned(),
                    schema: schema.to_owned(),
                    table: table.to_owned(),
                },
                scoped,
                filters,
            ))
        })();
        Some(result)
    }

    /// Normalize inherited connectors only at the request boundary. Both grid
    /// refreshes and fresh SQL previews consume this exact same applied plan.
    pub(crate) fn effective_structured_filter(&self) -> Vec<FilterCondition> {
        self.structured_filter
            .iter()
            .cloned()
            .enumerate()
            .map(|(i, mut row)| {
                row.connector = if i == 0 {
                    None
                } else {
                    row.connector.or(Some(self.structured_logic))
                };
                row
            })
            .collect()
    }

    pub(crate) fn clear_structured_filters(&mut self) {
        self.structured_filter.clear();
        self.grid.quick_filter_error = None;
        self.grid.quick_filter_pending_blur = None;
        self.structured_logic = FilterConnector::And;
        self.grid.filter_draft_logic = FilterConnector::And;
        self.grid.filter_mode = crate::components::filter_editor::FilterPanelMode::Structured;
        self.grid.filter_editor_host.any_column_edit = rune::TextEdit::new(String::new());
        self.grid.filter_editor_host.raw_where_edit = rune::TextEdit::new(String::new());
    }
}

fn foreign_key_table<'a>(
    catalog: &'a datazen_ui_api::Catalog,
    engine: &str,
    source: &str,
    bound: Option<&datazen_ui_api::NativeStructureTarget>,
    reference: &str,
) -> Option<(&'a str, &'a str, &'a str, bool)> {
    let relations = || {
        catalog.databases.iter().flat_map(|db| {
            db.schemas.iter().flat_map(move |schema| {
                schema
                    .tables
                    .iter()
                    .map(move |name| (db.name.as_str(), schema.name.as_str(), name.as_str()))
            })
        })
    };
    let mut sources = relations().filter(|(db, schema, table)| {
        *table == source
            && bound.is_none_or(|owner| owner.database == *db && owner.schema == *schema)
    });
    let (database, _, _) = sources.next()?;
    if sources.next().is_some() {
        return None;
    }
    let mut candidates = relations().filter(|(db, schema, table)| match engine {
        "postgresql" => *db == database && reference == format!("{schema}.{table}"),
        "mysql" => (*db == database && reference == *table) || reference == format!("{db}.{table}"),
        _ => *db == database && reference == *table,
    });
    let (db, schema, target) = candidates.next()?;
    let scoped = bound.is_some()
        || relations()
            .filter(|(_, _, name)| *name == target)
            .take(2)
            .count()
            > 1;
    (candidates.next().is_none() && (!scoped || engine != "sqlite"))
        .then_some((db, schema, target, scoped))
}

fn foreign_key_value(grid: &super::DataGrid, row: u32, column: u32) -> Option<serde_json::Value> {
    use crate::components::data_table::detail_panel::OwnedValue;
    match grid.detail_value(row, column) {
        OwnedValue::Text(value) => Some(serde_json::Value::String(value.to_owned())),
        OwnedValue::Scalar(value) => {
            let scalar: serde_json::Value = serde_json::from_str(value).ok()?;
            (scalar.is_number() || scalar.is_boolean()).then_some(scalar)
        }
        _ => None,
    }
}

pub(super) fn has_explicit_logic(s: &AppState) -> bool {
    s.grid.filter_extra.iter().any(|r| r.connector.is_some())
}

pub(super) fn applied(s: &AppState) -> Vec<FilterCondition> {
    if !s.structured_filter.is_empty() {
        return s.structured_filter.clone();
    }
    s.filter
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
    let (col, op, value, connector) = if index == 0 {
        if !s.grid.filter_first_present {
            return Ok(None);
        }
        (
            s.grid.filter_panel_column,
            s.grid.filter_panel_operator,
            s.grid.filter_panel_value.text.as_str(),
            None,
        )
    } else {
        let r = s.grid.filter_extra.get(index - 1).ok_or(())?;
        (r.column, r.operator, r.value.text.as_str(), r.connector)
    };
    let text = value.trim();
    let (_, operator) = *OPS.get(op).ok_or(())?;
    let value = if !needs_value(op) {
        None
    } else {
        if text.is_empty() {
            return Ok(None);
        }
        let ty = s
            .grid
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
    let column = s.grid.column_name(col).ok_or(())?.to_owned();
    Ok(Some(FilterCondition {
        column,
        operator,
        value,
        connector,
    }))
}

pub(super) fn draft(s: &AppState) -> Result<Vec<FilterCondition>, ()> {
    if !s.grid.filter_first_present {
        return Ok(vec![]);
    }
    let mut rows = Vec::new();
    for i in 0..=s.grid.filter_extra.len() {
        match draft_row(s, i)? {
            Some(row) => rows.push(row),
            None if s.grid.filter_extra.is_empty() => (),
            None => return Err(()),
        }
    }
    Ok(rows)
}

pub(super) fn add_row(s: &mut AppState, owner: (u32, u32)) {
    if panel_owner(s) != Some(owner) || !panel_open(s) || s.table_loading.is_some() {
        return;
    }
    if s.grid.filter_first_present {
        s.grid.filter_extra.push(Draft::new());
        s.grid.filter_editing = Some(s.grid.filter_extra.len());
    } else {
        s.grid.filter_first_present = true;
        s.grid.filter_editing = Some(0);
    }
}

pub(super) fn finish_row_edit(
    s: &mut AppState,
    owner: (u32, u32),
    index: usize,
    tx: &mut rune::Tx,
) {
    if panel_owner(s) != Some(owner)
        || !panel_open(s)
        || s.table_loading.is_some()
        || !matches!(draft_row(s, index), Ok(Some(_)))
    {
        return;
    }
    s.grid.filter_editing = None;
    tx.focus(format!("filter-chip-{index}-edit"), tx.by_keys());
}

pub(super) fn remove_row(s: &mut AppState, owner: (u32, u32), index: usize) {
    if panel_owner(s) != Some(owner)
        || !panel_open(s)
        || s.table_loading.is_some()
        || !s.grid.filter_first_present
        || index > s.grid.filter_extra.len()
    {
        return;
    }
    s.grid.filter_picker = None;
    if index == 0 {
        if s.grid.filter_extra.is_empty() {
            s.grid.filter_first_present = false;
            s.grid.filter_panel_column = 0;
            s.grid.filter_panel_operator = 0;
            s.grid.filter_panel_value = rune::TextEdit::new(String::new());
        } else {
            let next = s.grid.filter_extra.remove(0);
            s.grid.filter_panel_column = next.column;
            s.grid.filter_panel_operator = next.operator;
            s.grid.filter_panel_value = next.value;
        }
    } else {
        s.grid.filter_extra.remove(index - 1);
    }
    s.grid.filter_editing = s.grid.filter_editing.and_then(|current| {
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
    panel_owner(s).is_some_and(|owner| s.grid.filter_panel_owner == Some(owner))
}

pub(super) fn set_panel(s: &mut AppState, owner: (u32, u32), open: bool) {
    if panel_owner(s) != Some(owner) || s.table_loading.is_some() {
        return;
    }
    if open && s.grid.filter_draft_owner != Some(owner) {
        s.grid.filter_picker = None;
        s.grid.filter_draft_owner = Some(owner);
        s.grid.filter_draft_logic = s.structured_logic;
        let applied = applied(s);
        s.grid.filter_mode = crate::components::filter_editor::FilterPanelMode::Structured;
        s.grid.filter_editor_host.any_column_edit = rune::TextEdit::new(String::new());
        s.grid.filter_editor_host.raw_where_edit = rune::TextEdit::new(String::new());
        install_draft(s, &applied, true);
    }
    s.grid.filter_panel_owner = open.then_some(owner);
    if !open {
        s.grid.filter_sql_menu = None;
        s.grid.filter_picker = None;
    }
}

fn install_draft(s: &mut AppState, applied: &[FilterCondition], seed_empty: bool) {
    let row = |f: &FilterCondition| Draft {
        column: (0..s.grid.cols)
            .find(|&i| s.grid.column_name(i) == Some(f.column.as_str()))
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
    let first = applied.first().map(row).unwrap_or_else(Draft::new);
    s.grid.filter_first_present = seed_empty || !applied.is_empty();
    s.grid.filter_editing = (seed_empty && applied.is_empty()).then_some(0);
    s.grid.filter_extra = extra;
    s.grid.filter_panel_column = first.column;
    s.grid.filter_panel_value = first.value;
    s.grid.filter_panel_operator = first.operator;
}

pub(super) fn apply_toolbar_conditions(s: &mut AppState, conditions: Vec<FilterCondition>) {
    let logic = conditions
        .get(1)
        .and_then(|condition| condition.connector)
        .unwrap_or(FilterConnector::And);
    if s.structured_filter == conditions
        && s.structured_logic == logic
        && s.filter.is_none()
        && s.selected_bound_value_filter().is_none()
    {
        return;
    }
    install_toolbar_conditions(s, conditions, logic);
    reveal_toolbar_conditions(s);
    s.reload_table_page();
}

pub(super) fn reveal_toolbar_conditions(s: &mut AppState) {
    if !s.structured_filter.is_empty() {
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
        s.bound_value_filters.remove(&tab.id);
    }
    s.grid.filter_mode = crate::components::filter_editor::FilterPanelMode::Structured;
    s.grid.filter_draft_logic = logic;
    s.grid.filter_picker = None;
    install_draft(s, &conditions, panel_open(s));
    s.filter = None;
    s.structured_filter = conditions;
    s.structured_logic = logic;
    s.table_page = 0;
}

pub(super) fn any_column_expansion(s: &AppState, text: &str) -> datazen_ui_api::AnyColumnExpansion {
    use datazen_ui_api::{types::ColumnSchema, AnyColumnFilterOptions, ValueSearchTypeGroup};
    let columns = (0..s.grid.cols)
        .filter_map(|i| {
            s.grid.column_name(i).map(|name| ColumnSchema {
                name: name.into(),
                data_type: s.grid.column_type(i).unwrap_or_default().into(),
                ..Default::default()
            })
        })
        .collect::<Vec<_>>();
    // Pinned SQLite driver declaration: LIKE may read numeric and date/time
    // text representations in addition to text, enums, and unknown types.
    datazen_ui_api::expand_any_column_filter(
        &columns,
        text,
        &AnyColumnFilterOptions {
            groups: vec![ValueSearchTypeGroup::Number, ValueSearchTypeGroup::Datetime],
            hints: None,
        },
    )
}

pub(super) fn set_mode(
    s: &mut AppState,
    owner: (u32, u32),
    mode: crate::components::filter_editor::FilterPanelMode,
) {
    if panel_owner(s) != Some(owner) || !panel_open(s) || s.table_loading.is_some() {
        return;
    }
    s.grid.filter_picker = None;
    s.grid.filter_mode = mode;
}

pub(super) fn apply_any_column(s: &mut AppState, owner: (u32, u32), value: &str) {
    use crate::components::filter_editor::FilterPanelMode;
    if panel_owner(s) != Some(owner)
        || !panel_open(s)
        || s.table_loading.is_some()
        || s.grid.filter_mode != FilterPanelMode::AnyColumn
        || value.trim().is_empty()
    {
        return;
    }
    let expansion = any_column_expansion(s, value);
    if expansion.conditions.is_empty() {
        install_draft(s, &[], false);
        s.filter_editor = rune::TextEdit::new(String::new());
        s.apply_filter();
        return;
    }
    install_draft(s, &expansion.conditions, false);
    s.grid.filter_draft_logic = FilterConnector::Or;
    s.filter = None;
    s.filter_editor = rune::TextEdit::new(String::new());
    s.structured_filter = expansion.conditions;
    s.structured_logic = FilterConnector::Or;
    s.table_page = 0;
    s.reload_table_page();
}

pub(super) fn apply_panel(s: &mut AppState, owner: (u32, u32)) {
    if panel_owner(s) != Some(owner) || !panel_open(s) || s.table_loading.is_some() {
        return;
    }
    let Ok(draft) = draft(s) else {
        return;
    };
    s.grid.filter_picker = None;
    s.filter = None;
    s.filter_editor = rune::TextEdit::new(String::new());
    s.structured_filter = draft;
    s.structured_logic = s.grid.filter_draft_logic;
    s.table_page = 0;
    s.reload_table_page();
}

fn owned(state: &AppState) -> Option<(HeaderLease, &NativeAppliedTablePlan)> {
    if state.ai_chat_open || !panel_open(state) {
        return None;
    }
    let owner = super::freeze::Owner::current(state)?;
    if state.grid.filter_sql_owner != Some((owner.tab, owner.session, state.read_generation)) {
        return None;
    }
    let (applied, plan) = state.grid.applied_plan.as_ref()?;
    if state.filter.as_ref() != applied.as_ref() {
        return None;
    }
    Some((header_lease(state)?, plan))
}

fn alive(state: &AppState, lease: HeaderLease, epoch: u64) -> bool {
    state.grid.filter_sql_menu == Some((lease, epoch))
        && owned(state).is_some_and(|(current, _)| current == lease)
}

pub(crate) fn blocks_grid_keys(state: &AppState) -> bool {
    state
        .grid
        .filter_sql_menu
        .is_some_and(|(lease, epoch)| alive(state, lease, epoch))
}

pub(crate) fn retire_stale(state: &mut AppState, now: f64) -> bool {
    if state.grid.filter_sql_menu.is_some() && !blocks_grid_keys(state) {
        state.grid.filter_sql_menu = None;
        return true;
    }
    if state
        .grid
        .filter_sql_copied_until
        .is_some_and(|deadline| now >= deadline)
    {
        state.grid.filter_sql_copied_until = None;
        return true;
    }
    false
}

pub(super) fn trigger(state: &AppState, dark: bool) -> Option<El> {
    // A pending read must not leave a stale actionable preview. Keep the control
    // visible but disabled for the currently loaded ordinary SQLite table.
    super::freeze::Owner::current(state)?;
    let lease = owned(state).map(|(lease, _)| lease);
    Some(preview_sql_button(
        dark,
        lease.is_none(),
        Rc::new(move |s: &mut AppState| {
            let Some(lease) = lease else { return };
            if !owned(s).is_some_and(|(current, _)| current == lease) {
                return;
            }
            enqueue_preview(s, lease, None, PreviewOpener::Structured);
        }),
    ))
}

#[derive(Clone, Copy, Debug)]
pub(super) enum PreviewOpener {
    Structured,
    RawInput,
    RawButton,
}

impl PreviewOpener {
    fn key(self) -> &'static str {
        match self {
            Self::Structured => "filter-preview-sql",
            Self::RawInput => "raw-where-input",
            Self::RawButton => "raw-where-preview",
        }
    }
}

pub(super) fn preview_raw(
    s: &mut AppState,
    owner: (u32, u32),
    value: String,
    opener: PreviewOpener,
) {
    use crate::components::filter_editor::FilterPanelMode;
    if panel_owner(s) != Some(owner) || s.grid.filter_mode != FilterPanelMode::RawSql {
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
    s.grid.filter_sql_copied_until = None;
    s.filter_sql_request_id = s.filter_sql_request_id.wrapping_add(1);
    let epoch = s.filter_sql_request_id;
    let table = s.grid.table_label().to_owned();
    let sort = s.manual_sort_for_table(&table).cloned();
    let page_size = s.effective_table_page_size(&table);
    let request = AdapterJob::PreviewTableRead {
        epoch,
        table,
        page: s.table_page,
        page_size,
        sort,
        filter: if raw { None } else { s.filter.clone() },
        structured: if raw {
            vec![]
        } else {
            s.effective_structured_filter()
        },
        raw_preview,
    };
    s.grid.filter_sql_menu = Some((lease, epoch));
    s.grid.filter_sql_preview_opener = opener;
    s.grid.filter_sql_result = match s.desktop.begin_job(request) {
        true => None, // loading, never substitute the preceding read
        false => Some(Err(crate::i18n::t("tableData.loadFailed").into())),
    };
}

pub(crate) fn deliver(
    s: &mut AppState,
    epoch: u64,
    result: Result<NativeAppliedTablePlan, String>,
) {
    let Some((lease, active)) = s.grid.filter_sql_menu else {
        return;
    };
    if s.grid.filter_sql_result.is_none() && active == epoch && alive(s, lease, epoch) {
        s.grid.filter_sql_result = Some(result);
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some((lease, epoch)) = state.grid.filter_sql_menu else {
        return;
    };
    if !alive(state, lease, epoch) {
        return;
    }
    let result = state.grid.filter_sql_result.as_ref();
    let error = result.and_then(|r| r.as_ref().err()).map(String::as_str);
    let preview = result
        .and_then(|r| r.as_ref().ok())
        .map(|plan| TableReadPreviewSql {
            data_sql: plan.data_sql.clone(),
            count_sql: plan.count_sql.clone(),
            exact_count_sql: plan.exact_count_sql.clone(),
            count_kind: match plan.count_kind {
                NativeTablePlanCount::Exact => CountStrategy::Exact,
                NativeTablePlanCount::Estimated => CountStrategy::Estimated,
                NativeTablePlanCount::Unsupported => CountStrategy::Unsupported,
            },
        });
    let opener = state.grid.filter_sql_preview_opener.key();
    FilterSqlPreviewDialog::<AppState>::new()
        .open(true)
        .open_epoch(epoch)
        .preview(preview.as_ref())
        .error(error)
        .copied(state.grid.filter_sql_copied_until.is_some())
        .on_copy_tx(move |s, tx| {
            if alive(s, lease, epoch) {
                s.grid.filter_sql_copied_until = Some(tx.clock() + 1.5);
            }
        })
        .copy_guard(move |s| alive(s, lease, epoch))
        .on_close_tx(move |s, tx| {
            if alive(s, lease, epoch) {
                s.grid.filter_sql_result = None;
                s.grid.filter_sql_menu = None;
                tx.focus(opener, tx.by_keys());
            }
        })
        .build(dark, layer);
}
