
pub use datazen_ui_api::FilterConnector;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterValue {
    None,
    Single(String),
    Pair(String, String),
    Tokens(Vec<String>),
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilterColumn {
    pub name: String,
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
