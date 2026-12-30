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

/// Only the live drag gesture can decorate the last rendered snapshot.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum DropMarker {
    #[default]
    None,
    Before,
    After,
    Group,
}

crate::state_macros::state_with_defaults! {
    pub struct TreeRowHostPort<S> {
        pub drop_marker: DropMarker = DropMarker::None,
        pub kv_count: Option<usize>,
        pub on_action: Option<Rc<dyn Fn(&mut S, RowAction) + 'static>>,
    }
}

impl<S: 'static> TreeRowHostPort<S> {
    /// An unwired tree stays inert. Snapshot the intent only for wired rows.
    pub(super) fn press(&self, row: rune::El, action: impl FnOnce() -> RowAction) -> rune::El {
        let Some(send) = self.on_action.clone() else {
            return row;
        };
        let action = action();
        row.on_press(move |state: &mut S| send(state, action.clone()))
    }
}
