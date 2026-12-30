//! Ownership of destructive navigator actions. Each command has one slot:
//! a second click cannot replace the object under an open confirmation.
use datazen_ui_api::{
    DesktopAdapter, NativeQueryToolTarget, NativeRelationKind, NativeStructureTarget,
};
use std::{collections::HashMap, sync::mpsc::Receiver};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Database,
    Relation,
    Schema,
    Truncate,
}

impl Kind {
    pub fn dialog(self) -> &'static str {
        match self {
            Self::Database => "native-drop-database-confirm",
            Self::Relation => "native-drop-relation-confirm",
            Self::Schema => "native-drop-schema-confirm",
            Self::Truncate => "native-truncate-table-confirm",
        }
    }
}

#[derive(Clone)]
pub(crate) enum Action {
    DropDatabase(NativeQueryToolTarget, String),
    DropSchema(NativeQueryToolTarget, String, String),
    DropRelation(NativeStructureTarget, NativeRelationKind),
    Truncate(NativeStructureTarget),
}

type Reply = Receiver<Result<(), String>>;

impl Action {
    pub fn kind(&self) -> Kind {
        match self {
            Self::DropDatabase(..) => Kind::Database,
            Self::DropSchema(..) => Kind::Schema,
            Self::DropRelation(..) => Kind::Relation,
            Self::Truncate(_) => Kind::Truncate,
        }
    }

    pub fn submit(&self, desktop: &mut dyn DesktopAdapter) -> Result<Reply, String> {
        match self {
            Self::DropDatabase(t, db) => desktop.submit_native_drop_database(t.clone(), db.clone()),
            Self::DropSchema(t, db, schema) => {
                desktop.submit_native_drop_schema(t.clone(), db.clone(), schema.clone())
            }
            Self::DropRelation(t, kind) => desktop.submit_native_drop_relation(t.clone(), *kind),
            Self::Truncate(t) => desktop.submit_native_truncate_table(t.clone()),
        }
    }
}

pub(crate) struct Request {
    pub id: u64,
    pub action: Action,
    pub token: String,
    pub opener: String,
    pub ring: bool,
}

pub(crate) enum Pending {
    Confirm(Request),
    Running(Action, Reply),
}

#[derive(Default)]
pub(crate) struct Commands {
    serial: u64,
    pub pending: HashMap<Kind, Pending>,
}

impl Commands {
    pub fn request(&mut self, action: Action, token: String, opener: String, ring: bool) {
        let kind = action.kind();
        if self.pending.contains_key(&kind) {
            return;
        }
        self.serial = self.serial.saturating_add(1);
        self.pending.insert(
            kind,
            Pending::Confirm(Request {
                id: self.serial,
                action,
                token,
                opener,
                ring,
            }),
        );
    }

    pub fn take_confirmation(&mut self, kind: Kind, id: u64) -> Option<Request> {
        if !matches!(self.pending.get(&kind),Some(Pending::Confirm(r)) if r.id == id) {
            return None;
        }
        match self.pending.remove(&kind)? {
            Pending::Confirm(request) => Some(request),
            Pending::Running(..) => None,
        }
    }
}
