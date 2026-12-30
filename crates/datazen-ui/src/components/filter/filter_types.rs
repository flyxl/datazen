//! Data shared by the condition editor, chips and table filters.

pub use datazen_ui_api::FilterConnector;

/// The value of a filter condition, shaped like the React operator's value
/// control: none, one literal, a pair (`between`), or a token list (`in`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterValue {
    None,
    Single(String),
    Pair(String, String),
    Tokens(Vec<String>),
}

/// A filter condition in the shape the chip renders. `operator` is the React
/// operator id (`eq`, `between`, …); its label is `filter.<operator>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterCondition {
    pub column: String,
    pub operator: &'static str,
    pub value: FilterValue,
    pub connector: Option<FilterConnector>,
}

impl FilterCondition {
    pub fn new(column: impl Into<String>, operator: &'static str, value: FilterValue) -> Self {
        FilterCondition {
            column: column.into(),
            operator,
            value,
            connector: None,
        }
    }

    crate::ui::setters! {
        pub connector: Option<FilterConnector>;
    }
}

/// A column the filter editor can filter on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterColumn {
    pub name: String,
    /// React's `type` — the driver's type string; `None` = text operators.
    pub data_type: Option<String>,
}

impl FilterColumn {
    pub fn new(name: impl Into<String>, data_type: Option<&str>) -> Self {
        FilterColumn {
            name: name.into(),
            data_type: data_type.map(str::to_owned),
        }
    }
}
