
use serde::{Deserialize, Serialize};

wire_enum! {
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

pub const DEFAULT_ROW_COUNT_MODE: RowCountMode = RowCountMode::Auto;

pub const DEFAULT_ROW_COUNT_ESTIMATE_THRESHOLD: u64 = 200_000;

pub const DEFAULT_TABLE_SORT: DefaultTableSort = DefaultTableSort::PrimaryKeyAsc;

pub const DEFAULT_GRID_DENSITY: GridDensity = GridDensity::Standard;

pub const DEFAULT_GRID_ALTERNATING_ROWS: bool = true;

pub const DEFAULT_GRID_ROW_NUMBERS: bool = true;

pub const DEFAULT_GRID_AUTO_HIDE_SCROLLBAR: bool = false;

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
