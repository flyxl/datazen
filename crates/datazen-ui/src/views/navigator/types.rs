
use super::build_flat_rows::inputs::{DatabaseObject, TableInfo, TableType};

pub const NAVIGATOR_ROW_HEIGHT: f32 = 28.0;

pub type DepthPair = (usize, usize);

#[derive(Clone, Debug, PartialEq)]
pub enum NavigatorRow {
    Section {
        depth_pair: DepthPair,
        section: &'static str,
        display_name: String,
        count: usize,
        expanded: bool,
    },
    Group {
        depth_pair: DepthPair,
        group_name: String,
        display_name: String,
        count: usize,
        expanded: bool,
    },
    Connection {
        depth_pair: DepthPair,
        id: String,
        name: String,
        engine: String,
        section_group: String,
        is_selected: bool,
        status: String,
        expanded: bool,
        match_payload: Option<super::build_flat_rows::deps::locator::ConnectionMatch>,
    },
    Db {
        depth_pair: DepthPair,
        connection_id: String,
        db_session_id: String,
        db_name: String,
        expanded: bool,
        loading: bool,
        is_open: bool,
    },
    Schema {
        depth_pair: DepthPair,
        connection_id: String,
        db_name: String,
        schema_name: String,
        expanded: bool,
    },
    Category {
        depth_pair: DepthPair,
        key: String,
        db_name: String,
        cat_id: &'static str,
        cat_label_key: &'static str,
        count: usize,
        expanded: bool,
    },
    Table {
        depth_pair: DepthPair,
        item: TableInfo,
        cat_id: &'static str,
        is_selected: bool,
        connection_id: String,
        db_session_id: String,
        db_name: String,
    },
    Object {
        depth_pair: DepthPair,
        obj: DatabaseObject,
        cat_id: &'static str,
        connection_id: String,
        db_name: String,
        schema_name: Option<String>,
    },
    KvDb {
        depth_pair: DepthPair,
        connection_id: String,
        db_session_id: String,
        db_name: String,
        is_selected: bool,
        db_counts_command: Option<String>,
    },
    DbLoading {
        depth_pair: DepthPair,
        owner_key: String,
    },
    DbError {
        depth_pair: DepthPair,
        owner_key: String,
        message: String,
    },
    NamespaceNode {
        depth_pair: DepthPair,
        name: String,
        expanded: bool,
        is_leaf: bool,
        leaf_kind: Option<TableType>,
        segments: Vec<String>,
        key: String,
        connection_id: String,
        db_session_id: String,
    },
    EmptyGroup {
        depth_pair: DepthPair,
        group_name: String,
    },
    NoConnections {
        depth_pair: DepthPair,
    },
}

impl NavigatorRow {
    pub fn depth(&self) -> usize {
        self.depth_pair().0
    }

    pub fn level_depth(&self) -> usize {
        self.depth_pair().1
    }

    pub fn depth_pair(&self) -> DepthPair {
        match self {
            Self::Section { depth_pair, .. }
            | Self::Group { depth_pair, .. }
            | Self::Connection { depth_pair, .. }
            | Self::Db { depth_pair, .. }
            | Self::Schema { depth_pair, .. }
            | Self::Category { depth_pair, .. }
            | Self::Table { depth_pair, .. }
            | Self::Object { depth_pair, .. }
            | Self::KvDb { depth_pair, .. }
            | Self::DbLoading { depth_pair, .. }
            | Self::DbError { depth_pair, .. }
            | Self::NamespaceNode { depth_pair, .. }
            | Self::EmptyGroup { depth_pair, .. }
            | Self::NoConnections { depth_pair } => *depth_pair,
        }
    }

    pub fn set_level_depth(&mut self, level_depth: usize) {
        let (depth, _) = self.depth_pair();
        let pair = (depth, level_depth);
        match self {
            Self::Section { depth_pair, .. }
            | Self::Group { depth_pair, .. }
            | Self::Connection { depth_pair, .. }
            | Self::Db { depth_pair, .. }
            | Self::Schema { depth_pair, .. }
            | Self::Category { depth_pair, .. }
            | Self::Table { depth_pair, .. }
            | Self::Object { depth_pair, .. }
            | Self::KvDb { depth_pair, .. }
            | Self::DbLoading { depth_pair, .. }
            | Self::DbError { depth_pair, .. }
            | Self::NamespaceNode { depth_pair, .. }
            | Self::EmptyGroup { depth_pair, .. }
            | Self::NoConnections { depth_pair } => *depth_pair = pair,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Section { .. } => "section",
            Self::Group { .. } => "group",
            Self::Connection { .. } => "connection",
            Self::Db { .. } => "db",
            Self::Schema { .. } => "schema",
            Self::Category { .. } => "category",
            Self::Table { .. } => "table",
            Self::Object { .. } => "object",
            Self::KvDb { .. } => "kv-db",
            Self::DbLoading { .. } => "db-loading",
            Self::DbError { .. } => "db-error",
            Self::NamespaceNode { .. } => "namespace-node",
            Self::EmptyGroup { .. } => "empty-group",
            Self::NoConnections { .. } => "no-connections",
        }
    }
}

pub fn row_key(row: &NavigatorRow) -> String {
    match row {
        NavigatorRow::Section { section, .. } => format!("sec:{section}"),
        NavigatorRow::Group { group_name, .. } => format!("grp:{group_name}"),
        NavigatorRow::Connection {
            id, section_group, ..
        } => {
            format!("conn:{section_group}:{id}")
        }
        NavigatorRow::Db {
            connection_id,
            db_name,
            ..
        } => {
            format!("db:{connection_id}:{db_name}")
        }
        NavigatorRow::Schema {
            connection_id,
            db_name,
            schema_name,
            ..
        } => {
            format!("schema:{connection_id}:{db_name}:{schema_name}")
        }
        NavigatorRow::Category { key, .. } => format!("cat:{key}"),
        NavigatorRow::Table {
            connection_id,
            db_name,
            item,
            ..
        } => {
            format!(
                "tbl:{connection_id}:{db_name}:{}:{}",
                item.schema.as_deref().unwrap_or(""),
                item.name
            )
        }
        NavigatorRow::Object {
            connection_id,
            db_name,
            schema_name,
            cat_id,
            obj,
            ..
        } => {
            format!(
                "obj:{connection_id}:{db_name}:{}:{cat_id}:{}:{}:{}",
                schema_name.as_deref().unwrap_or(""),
                obj.kind,
                obj.schema.as_deref().unwrap_or(""),
                obj.name
            )
        }
        NavigatorRow::KvDb {
            connection_id,
            db_name,
            ..
        } => {
            format!("kv:{connection_id}:{db_name}")
        }
        NavigatorRow::DbLoading { owner_key, .. } => format!("loading:{owner_key}"),
        NavigatorRow::DbError { owner_key, .. } => format!("error:{owner_key}"),
        NavigatorRow::NamespaceNode { key, .. } => format!("ns:{key}"),
        NavigatorRow::EmptyGroup { group_name, .. } => format!("empty:{group_name}"),
        NavigatorRow::NoConnections { .. } => "no-connections".to_owned(),
    }
}
