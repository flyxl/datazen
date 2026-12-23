//! Primary actions forwarded from the navigator rows to the host.

use std::rc::Rc;

/// Every intent a row can emit. Grouped in one enum so tests can observe the
/// full journey without faking a host store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowAction {
    ToggleGroup(String),
    SelectConnection(String),
    OpenConnection(String),
    ToggleConnection {
        connection_id: String,
        section_group: String,
    },
    ToggleDatabase {
        connection_id: String,
        db_name: String,
    },
    ToggleSchema(String),
    ToggleCategory {
        key: String,
        cat_id: String,
    },
    ToggleNamespace(String),
    SelectTable {
        name: String,
        schema: Option<String>,
        database: String,
    },
    SelectKvDb {
        connection_id: String,
        db_name: String,
    },
    NewConnection,
    SelectObject,
}

pub struct TreeRowHostPort<S> {
    pub on_action: Option<Rc<dyn Fn(&mut S, RowAction) + 'static>>,
}

impl<S> Default for TreeRowHostPort<S> {
    fn default() -> Self {
        Self { on_action: None }
    }
}
