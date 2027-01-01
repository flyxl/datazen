//! The table-read settings the aggregate re-exports — ported from React
//! `packages/frontend/src/types/settings.ts` (tasklist T255; the aggregate
//! slice landed with `types/index.ts`, T211).
//!
//! React's `types/index.ts` re-exports `DefaultTableSort`, `GridDensity`
//! and `RowCountMode` from `./settings` — the three settings a table read
//! consults before it asks the host for rows. The TS file's own header
//! records why they live there — not in `@datazen/backend-client`: they are
//! **host** preferences (the shared transport carries a whitelist of
//! portable preferences, and these are about how a grid reads a table).
//! The shared types and their defaults are available through
//! `datazen_ui_api::types` to the table, query result and settings views.
//!
//! Pure contracts — no IO, no state — so the module compiles for wasm32
//! exactly like its `chart_types` sibling.

use serde::{Deserialize, Serialize};

wire_enum! {
    /// React `RowCountMode = 'auto' | 'exact' | 'estimated' | 'none'` — how a
    /// table read obtains its row count.
    ///
    /// - `auto` — the host does not force a strategy: the driver declares what
    ///   it can do, and the grid shows whatever the driver answered (today's
    ///   behaviour, and the default for that reason);
    /// - `exact` — always `COUNT(*)`, however expensive;
    /// - `estimated` — ask for an estimate when the database has one; the host
    ///   falls back to an exact count when it does not;
    /// - `none` — do not count at all; the pager then shows the page number
    ///   only.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum RowCountMode {
        Auto => "auto",
        Exact => "exact",
        Estimated => "estimated",
        None => "none",
    }
}

impl RowCountMode {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "exact" => Some(Self::Exact),
            "estimated" => Some(Self::Estimated),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

wire_enum! {
    /// React `DefaultTableSort = 'primaryKeyAsc' | 'primaryKeyDesc' | 'none'` —
    /// the order a table read uses when the user did not ask for one.
    ///
    /// - `primaryKeyAsc` — the driver's own default (today's behaviour);
    /// - `primaryKeyDesc` — the primary key, descending;
    /// - `none` — no order at all; paging may then repeat or skip rows, and
    ///   the grid says so.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum DefaultTableSort {
        PrimaryKeyAsc => "primaryKeyAsc",
        PrimaryKeyDesc => "primaryKeyDesc",
        None => "none",
    }
}

impl DefaultTableSort {
    pub const ALL: [Self; 3] = [Self::PrimaryKeyAsc, Self::PrimaryKeyDesc, Self::None];

    pub fn label_key(self) -> &'static str {
        match self {
            Self::PrimaryKeyAsc => "settings.defaultTableSort.primaryKeyAsc",
            Self::PrimaryKeyDesc => "settings.defaultTableSort.primaryKeyDesc",
            Self::None => "settings.defaultTableSort.none",
        }
    }

    /// Only the persisted global choices; the toolbar's inherit is not one.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "primaryKeyAsc" => Some(Self::PrimaryKeyAsc),
            "primaryKeyDesc" => Some(Self::PrimaryKeyDesc),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

wire_enum! {
    /// React `GridDensity = 'compact' | 'standard' | 'relaxed'` — the row
    /// density of the data grids (DB-17).
    ///
    /// The setting is a **delta**, not an absolute height: each grid keeps its
    /// own default row height (the table grid and the query-result grid
    /// differ), and the density shifts it. `standard` is a delta of zero, so
    /// the default changes nothing anywhere — the PRD's "do not change
    /// defaults" holds per grid.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum GridDensity {
        Compact => "compact",
        Standard => "standard",
        Relaxed => "relaxed",
    }
}

impl GridDensity {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Standard, Self::Relaxed];

    pub fn from_wire(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|density| density.as_str() == value)
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Compact => "settings.gridDensity.compact",
            Self::Standard => "settings.gridDensity.standard",
            Self::Relaxed => "settings.gridDensity.relaxed",
        }
    }
}

/// React `DEFAULT_ROW_COUNT_MODE: RowCountMode = 'auto'` — the default
/// row-count mode: nobody forces a strategy, the driver decides.
pub const DEFAULT_ROW_COUNT_MODE: RowCountMode = RowCountMode::Auto;

/// React `DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD = 200_000` — the default
/// threshold of the `auto` mode: above this many rows an automatic count
/// estimates instead of counting. A table of 200 001 rows is not worth a
/// full `COUNT(*)`.
pub const DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD: u64 = 200_000;

/// React `DEFAULT_TABLE_SORT: DefaultTableSort = 'primaryKeyAsc'` — the
/// default order: the driver's own default, which is the primary key
/// ascending.
pub const DEFAULT_TABLE_SORT: DefaultTableSort = DefaultTableSort::PrimaryKeyAsc;

/// React `DEFAULT_GRID_DENSITY: GridDensity = 'standard'` — the default
/// density: a delta of zero, the behaviour before the setting existed.
pub const DEFAULT_GRID_DENSITY: GridDensity = GridDensity::Standard;

/// React `DEFAULT_GRID_ALTERNATING_ROWS = true` — alternating row
/// backgrounds (DB-17). Default `true`: the grid has striped odd rows since
/// it exists — turning it off is the opt-in.
pub const DEFAULT_GRID_ALTERNATING_ROWS: bool = true;

/// React `DEFAULT_GRID_ROW_NUMBERS = true` — the row-number gutter (DB-17).
/// Default `true`: the `#` column has been there since the grid exists.
/// Turning it off trades the gutter's click-to-select affordance for one
/// more column of data.
pub const DEFAULT_GRID_ROW_NUMBERS: bool = true;

/// React `DEFAULT_GRID_AUTO_HIDE_SCROLLBAR = false` — auto-hide grid
/// scrollbars (DB-17). Default `false`: scrollbars stay visible — the
/// pre-setting behaviour. On, they appear only while the grid is hovered.
pub const DEFAULT_GRID_AUTO_HIDE_SCROLLBAR: bool = false;

/// A single authoritative read of table-read and grid-display preferences.
/// It is a process-local projection, not a second persisted settings document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableDataPreferences {
    pub row_count_mode: RowCountMode,
    pub row_count_estimate_threshold: u64,
    pub default_table_sort: DefaultTableSort,
    pub grid_density: GridDensity,
    pub grid_alternating_rows: bool,
    pub grid_row_numbers: bool,
    pub grid_auto_hide_scrollbar: bool,
}

impl Default for TableDataPreferences {
    fn default() -> Self {
        Self {
            row_count_mode: DEFAULT_ROW_COUNT_MODE,
            row_count_estimate_threshold: DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD,
            default_table_sort: DEFAULT_TABLE_SORT,
            grid_density: DEFAULT_GRID_DENSITY,
            grid_alternating_rows: DEFAULT_GRID_ALTERNATING_ROWS,
            grid_row_numbers: DEFAULT_GRID_ROW_NUMBERS,
            grid_auto_hide_scrollbar: DEFAULT_GRID_AUTO_HIDE_SCROLLBAR,
        }
    }
}

#[cfg(test)]
mod tests;
