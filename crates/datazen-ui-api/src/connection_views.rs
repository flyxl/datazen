//! Connection view contracts, ported from
//! `packages/frontend/src/lib/connectionViews/types.ts` — which itself only
//! re-exports `@datazen/driver-sdk`'s `types/connection-view.ts`, so this
//! module carries the Rust definitions of the four re-exported names.
//!
//! The vocabulary is what a driver-provided connection view receives from
//! the host workspace shell: the payload a node's context menu hands up, the
//! explicit connection a server-status/process-list panel binds to, the
//! table context the SQL actions carry, and the action surface the host
//! offers. Pure contracts — no Rune tree, no state — so the connection
//! window ports (tasklist T067/T110/T199) and the view registry port (T421)
//! consume them from here.
//!
//! React's `DatabaseType` is a string alias (`extension-points`'
//! `databaseTypes.ts`); the Rust side keeps the string. Deferred halves, with
//! their owners:
//!
//! - `onPanelClosed`, `selectTableRef`, `nodeContextMenuRef`, `actionsRef` —
//!   retained-mode plumbing (callback registration, `MutableRefObject`
//!   handshakes). Immediate-mode hosts answer per frame instead, so the
//!   wiring is designed by the workspace shell port (T110 ConnectionPage),
//!   not by this contract module.
//! - `kvSlotState` — the host-owned KV relay from driver-sdk `kv-slots.ts`
//!   and `lib/kvSlotState.ts`, ported by tasklist T545/T547.

/// The payload a connection view's context menu hands up for a node
/// (table, view, or blank canvas): what the node is and where the cursor was.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeContextMenuPayload {
    /// Driver-defined node kind (`"table"`, `"view"`, `"blank"`, …).
    pub kind: String,
    pub name: String,
    /// Cursor position in window coordinates, ready for menu placement.
    pub x: f32,
    pub y: f32,
    /// The node's schema, when the driver exposes schemas.
    pub schema: Option<String>,
}

/// The explicit connection a server panel binds to when the context menu
/// opens 服务器仪表盘 / 进程列表: the connection the user actually clicked,
/// not the ambient active one — so MySQL/PG panels cannot mix their data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionOpenTarget {
    /// Persistent connection id the user clicked.
    pub connection_id: String,
    /// Live database session id for that connection (may be resolved by the host).
    pub db_session_id: String,
    pub connection_name: String,
    /// Engine name (`DatabaseType` in React, a string alias).
    pub database_type: String,
}

wire_enum! {
    /// SQL actions available from a table's context menu.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TableSqlActionKind {
        OpenData => "openData",
        Select => "select",
        Insert => "insert",
        Update => "update",
        Ddl => "ddl",
    }
}

/// The object kinds `openObject` opens: React's
/// `'function' | 'procedure' | 'trigger' | 'sequence' | 'type'` literals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Function,
    Procedure,
    Trigger,
    Sequence,
    Type,
}

impl ObjectKind {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "function" => Some(Self::Function),
            "procedure" => Some(Self::Procedure),
            "trigger" => Some(Self::Trigger),
            "sequence" => Some(Self::Sequence),
            "type" => Some(Self::Type),
            _ => None,
        }
    }

    /// The literal React (and its tests) knows this object by.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Function => "function",
            Self::Procedure => "procedure",
            Self::Trigger => "trigger",
            Self::Sequence => "sequence",
            Self::Type => "type",
        }
    }
}

/// The `Pick<TableContextInput, 'database' | 'schema'>` half `newQuery`
/// receives: which database (and schema inside it) the new editor targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewQueryContext {
    pub database: String,
    /// React's `string | null` — no schema concept on this engine.
    pub schema: Option<String>,
}

/// Everything a table-level action needs to know about the table it acts
/// on, as the navigator's menus build it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableContextInput {
    pub connection_id: String,
    pub db_session_id: String,
    /// Engine name (`DatabaseType` in React, a string alias).
    pub database_type: String,
    pub database: String,
    /// React's `string | null` — no schema concept on this engine.
    pub schema: Option<String>,
    pub table_name: Option<String>,
    /// React's `string | null`.
    pub table_schema: Option<String>,
    pub view_name: Option<String>,
    /// React's `string | null`.
    pub view_schema: Option<String>,
    pub object_type: Option<String>,
    pub name: Option<String>,
}

/// The data half of what a driver-provided connection view receives from the
/// host shell (`ConnectionViewProps` in React). The callback/`ref` halves are
/// deferred — see the module docs for their owners.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionViewProps {
    /// Identity of the tab this view is rendered into. **Opaque**: a key and
    /// nothing else — do not parse it, do not assume a format. Unique per tab
    /// and stable for the tab's whole life; unlike `db_session_id` two tabs on
    /// one connection never share it.
    pub panel_id: String,
    /// Live database session id used for every query this view issues.
    pub db_session_id: String,
    /// Persistent saved-connection id (stable across restarts).
    pub connection_id: String,
    pub connection_name: String,
    /// Engine name (`DatabaseType` in React, a string alias).
    pub database_type: String,
    pub initial_database: Option<String>,
    /// Hide the view's own schema sidebar (used with an outer navigator tree).
    pub hide_sidebar: Option<bool>,
    /// Whether this view is the currently active (visible) tab.
    pub is_active: Option<bool>,
}

/// The host-side action surface a connection view may invoke — the Rust form
/// of React's `ConnectionViewActions` callback bag.
///
/// React marks the optional actions with `?:` and every caller guards with
/// `actions.openSqlFile?.()`; here the same optionality is a default no-op
/// body, so calling an action the host did not wire up does nothing instead
/// of failing to compile or panicking. The three actions React requires a
/// host to provide (`newQuery`, `openErDiagram`, `refresh`) have no default
/// body — a host that cannot answer them does not implement the contract.
pub trait ConnectionViewActions {
    /// Open a new query editor; returns whether the host opened one.
    /// React's return is `boolean | void` — every existing caller ignores
    /// the value, and the `void` half has no Rust counterpart, so the
    /// implementations that answered nothing now answer `false`.
    fn new_query(
        &mut self,
        initial_sql: Option<&str>,
        context: Option<&NewQueryContext>,
        title: Option<&str>,
    ) -> bool;

    /// Open the ER diagram, optionally focusing one table in one database.
    fn open_er_diagram(&mut self, focus_table: Option<&str>, database: Option<&str>);

    /// Refresh the navigator tree this view belongs to.
    fn refresh(&mut self);

    /// Open a table through one of its SQL actions. Optional in React.
    fn open_table_action(&mut self, context: &TableContextInput, action: TableSqlActionKind) {
        let _ = (context, action);
    }

    /// Open a `.sql` file picker. Optional in React.
    fn open_sql_file(&mut self) {}

    /// Start creating a table. Optional in React.
    fn create_table(&mut self) {}

    /// Open the create-database dialog. Optional in React.
    fn open_create_database(&mut self) {}

    /// Open the create-schema dialog. Optional in React.
    fn open_create_schema(&mut self) {}

    /// Open the create-user dialog. Optional in React.
    fn open_create_user(&mut self) {}

    /// Open a table's structure. Optional in React: menus drop the item
    /// unless the host exposes it.
    fn open_table_structure(&mut self, table_name: &str) {
        let _ = table_name;
    }

    /// Open a database object's editor. Optional in React.
    fn open_object(
        &mut self,
        kind: ObjectKind,
        name: &str,
        schema: Option<&str>,
        signature: Option<&str>,
        target_schema: Option<&str>,
        target_name: Option<&str>,
        database: Option<&str>,
    ) {
        let _ = (
            kind,
            name,
            schema,
            signature,
            target_schema,
            target_name,
            database,
        );
    }

    /// Open the query history. Optional in React.
    fn open_query_history(&mut self) {}

    /// Open the target connection's server dashboard; the context menu
    /// passes the clicked connection explicitly. Optional in React.
    fn open_server_status(&mut self, ctx: Option<&ConnectionOpenTarget>) {
        let _ = ctx;
    }

    /// Open the target connection's process list; the context menu passes
    /// the clicked connection explicitly. Optional in React.
    fn open_process_list(&mut self, ctx: Option<&ConnectionOpenTarget>) {
        let _ = ctx;
    }
}

#[cfg(test)]
mod tests;
