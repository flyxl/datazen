
#[derive(Clone, Debug, PartialEq)]
pub struct NodeContextMenuPayload {
    pub kind: String,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub schema: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionOpenTarget {
    pub connection_id: String,
    pub db_session_id: String,
    pub connection_name: String,
    pub database_type: String,
}

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TableSqlActionKind {
        OpenData => "openData",
        Select => "select",
        Insert => "insert",
        Update => "update",
        Ddl => "ddl",
    }
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewQueryContext {
    pub database: String,
    pub schema: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableContextInput {
    pub connection_id: String,
    pub db_session_id: String,
    pub database_type: String,
    pub database: String,
    pub schema: Option<String>,
    pub table_name: Option<String>,
    pub table_schema: Option<String>,
    pub view_name: Option<String>,
    pub view_schema: Option<String>,
    pub object_type: Option<String>,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConnectionViewProps {
    pub panel_id: String,
    pub db_session_id: String,
    pub connection_id: String,
    pub connection_name: String,
    pub database_type: String,
    pub initial_database: Option<String>,
    pub hide_sidebar: Option<bool>,
    pub is_active: Option<bool>,
}

pub trait ConnectionViewActions {
    fn new_query(
        &mut self,
        initial_sql: Option<&str>,
        context: Option<&NewQueryContext>,
        title: Option<&str>,
    ) -> bool;

    fn open_er_diagram(&mut self, focus_table: Option<&str>, database: Option<&str>);

    fn refresh(&mut self);

    fn open_table_action(&mut self, context: &TableContextInput, action: TableSqlActionKind) {
        let _ = (context, action);
    }

    fn open_sql_file(&mut self) {}

    fn create_table(&mut self) {}

    fn open_create_database(&mut self) {}

    fn open_create_schema(&mut self) {}

    fn open_create_user(&mut self) {}

    fn open_table_structure(&mut self, table_name: &str) {
        let _ = table_name;
    }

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

    fn open_query_history(&mut self) {}

    fn open_server_status(&mut self, ctx: Option<&ConnectionOpenTarget>) {
        let _ = ctx;
    }

    fn open_process_list(&mut self, ctx: Option<&ConnectionOpenTarget>) {
        let _ = ctx;
    }
}

#[cfg(test)]
mod tests;
