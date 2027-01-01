//! The Any Column filter (DBR-04) — ported from React
//! `packages/frontend/src/lib/anyColumnFilter.ts` (task T291, 82 lines).
//!
//! One value is matched across every text-searchable column. React's key
//! decision is that the expansion is a **generator of structured
//! conditions** — one `contains` condition per searchable column, joined
//! with `or` — and not a second query dialect. Everything downstream
//! (the operator whitelist, the SQL rendering, the preview, the count, the
//! saved views) already speaks `FilterCondition`; reusing that channel is
//! what keeps the Any Column filter from drifting from the structured one.
//!
//! Which columns are searchable follows the value search's declaration
//! (DBR-03): text / enum / unknown always, plus the type groups the driver
//! declared its `LIKE` can text-match. A column whose type is not in the
//! set is **skipped and reported**, never silently cast into the match — a
//! type-cast failure must not masquerade as "no match".
//!
//! ## Mirror rules applied
//!
//! - React's `options.groups.length === 0 ? 'text' : …` scope ladder is
//!   preserved exactly, including its quirk that a non-empty group list
//!   with no `number` maps to `text+datetime` (["number"] and
//!   ["datetime"] both being the only other legal groups).
//! - `value.trim()` is Unicode-aware [`str::trim`]; an empty trimmed value
//!   expands to **no conditions** (the caller's cue to clear the filter)
//!   while the searchable/skipped classification is still reported.
//! - Every emitted condition is `operator: contains`, `connector: 'or'`
//!   except the first (which has none), and its operand is the trimmed
//!   string — never a cast, never a driver-specific expression. This is a
//!   soft "match any column" question, not an irreversible hard filter.
//! - `FilterCondition`, `ColumnSchema`, `Value`, `CellTypeHints` and the
//!   scope/group vocabulary use the same type rules as the grid.
//! - No production `unwrap`/`expect`: the lookup is an exhaustive `match`
//!   on the closed scope enum, and all collection walks are plain loops.

mod scope;

use crate::cell_types::{resolve_cell_type, CellTypeHints};
#[cfg(test)]
use crate::cell_types::{CellType, CellTypeMatch, CellTypeRule};
use crate::connection_types::{ColumnSchema, Value};
use crate::filter_types::{FilterCondition, FilterConnector, FilterOperator};
pub use scope::{ValueSearchTypeGroup, ValueSearchTypeScope};

/// What the expansion produced: the conditions, and what it left out.
// `FilterCondition` carries a `Value` (serde_json::Value, not `Eq` because
// of its f64 arm), so the expansion is `PartialEq` only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnyColumnExpansion {
    /// One `contains` condition per searchable column, OR-joined.
    pub conditions: Vec<FilterCondition>,
    /// The columns the filter will actually search, in schema order.
    pub searchable_columns: Vec<String>,
    /// The columns skipped because their type is not text-searchable,
    /// in schema order. Reported so the UI can tell the user instead of
    /// silently dropping them.
    pub skipped_columns: Vec<String>,
}

/// React `expandAnyColumnFilter`'s `options` argument: the driver-declared
/// extra type groups and the (optional) dialect type hints.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnyColumnFilterOptions {
    pub groups: Vec<ValueSearchTypeGroup>,
    pub hints: Option<CellTypeHints>,
}

/// The React scope ladder over `options.groups`. Kept as a function so each
/// arm is independently testable and the empty-list default is pinned.
fn scope_for_groups(groups: &[ValueSearchTypeGroup]) -> ValueSearchTypeScope {
    if groups.is_empty() {
        ValueSearchTypeScope::Text
    } else if groups.contains(&ValueSearchTypeGroup::Number)
        && groups.contains(&ValueSearchTypeGroup::Datetime)
    {
        ValueSearchTypeScope::TextNumberDatetime
    } else if groups.contains(&ValueSearchTypeGroup::Number) {
        ValueSearchTypeScope::TextNumber
    } else {
        ValueSearchTypeScope::TextDatetime
    }
}

/// Expand a value into the structured conditions of the Any Column filter.
///
/// The value is matched as a `contains` (the shared filter layer escapes the
/// user's `%`), and an empty value expands to no conditions — the caller's
/// signal to clear the filter rather than ask a question that matches
/// nothing. Non-searchable columns are reported in `skipped_columns`, not
/// folded into a cast.
pub fn expand_any_column_filter(
    columns: &[ColumnSchema],
    value: &str,
    options: &AnyColumnFilterOptions,
) -> AnyColumnExpansion {
    let searchable = scope::cell_types_for_scope(scope_for_groups(&options.groups));
    let trimmed = value.trim();
    let mut conditions = Vec::new();
    let mut searchable_columns = Vec::new();
    let mut skipped_columns = Vec::new();

    for column in columns {
        let cell_type = resolve_cell_type(Some(&column.data_type), options.hints.as_ref());
        if !searchable.contains(&cell_type) {
            skipped_columns.push(column.name.clone());
            continue;
        }
        searchable_columns.push(column.name.clone());
        if trimmed.is_empty() {
            continue;
        }
        conditions.push(FilterCondition {
            column: column.name.clone(),
            operator: FilterOperator::Contains,
            value: Some(Value::String(trimmed.to_owned())),
            // Every condition joins the previous one with OR: the Any
            // Column question is "does the value appear in **any** column".
            connector: if conditions.is_empty() {
                None
            } else {
                Some(FilterConnector::Or)
            },
        });
    }

    AnyColumnExpansion {
        conditions,
        searchable_columns,
        skipped_columns,
    }
}

#[cfg(test)]
mod tests;
