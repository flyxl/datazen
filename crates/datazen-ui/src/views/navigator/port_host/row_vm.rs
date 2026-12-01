use super::super::navigator_tree_row::{RowConnectionStatus, RowKind, RowVm};
use super::super::types::NavigatorRow;

/// Translate the builder's row union into the row view model. The pair of
/// depths is carried over unchanged so paint indent and announced ARIA level
/// keep the deliberate disagreement a search introduces.
pub(super) fn row_vm(row: &NavigatorRow) -> RowVm {
    let (depth, level_depth) = row.depth_pair();
    let kind = match row {
        NavigatorRow::Section {
            section,
            display_name,
            count,
            expanded,
            depth_pair: _,
        } => RowKind::Section {
            section: (*section).to_owned(),
            display_name: display_name.clone(),
            count: *count,
            expanded: *expanded,
        },
        NavigatorRow::Group {
            group_name,
            display_name,
            count,
            expanded,
            depth_pair: _,
        } => RowKind::Group {
            group_name: group_name.clone(),
            display_name: display_name.clone(),
            count: *count,
            expanded: *expanded,
            drop_target: false,
        },
        NavigatorRow::Connection {
            id,
            name,
            engine,
            section_group,
            is_selected,
            status,
            expanded,
            match_payload,
            depth_pair: _,
        } => {
            let status = match status.as_str() {
                "connecting" => RowConnectionStatus::Connecting,
                "connected" => RowConnectionStatus::Connected,
                "error" => RowConnectionStatus::Error,
                _ => RowConnectionStatus::Idle,
            };
            // Keep the section qualifier: a connection painted in Recent and
            // again in All is two rows with two keys, as in React's `row_key`.
            let section_group = if section_group.is_empty() {
                None
            } else {
                Some(section_group.clone())
            };
            RowKind::Connection {
                id: id.clone(),
                name: name.clone(),
                engine: engine.clone(),
                section_group,
                is_selected: *is_selected,
                status,
                expanded: *expanded,
                match_reason: match_payload
                    .as_ref()
                    .map(|m| format!("{:?}", m.reason).to_ascii_lowercase()),
                match_context: match_payload.as_ref().map(|m| m.context.clone()),
                drop_before: false,
                drop_after: false,
            }
        }
        NavigatorRow::Db {
            connection_id,
            db_session_id,
            db_name,
            expanded,
            loading,
            is_open,
            depth_pair: _,
        } => RowKind::Db {
            connection_id: connection_id.clone(),
            db_session_id: db_session_id.clone(),
            db_name: db_name.clone(),
            expanded: *expanded,
            loading: *loading,
            is_open: *is_open,
        },
        NavigatorRow::Schema {
            connection_id,
            db_name,
            schema_name,
            expanded,
            depth_pair: _,
        } => RowKind::Schema {
            connection_id: connection_id.clone(),
            db_name: db_name.clone(),
            schema_name: schema_name.clone(),
            expanded: *expanded,
        },
        NavigatorRow::Category {
            key,
            cat_id,
            cat_label_key,
            count: _,
            expanded,
            db_name: _,
            depth_pair: _,
        } => RowKind::Category {
            key: key.clone(),
            cat_id: (*cat_id).to_owned(),
            label_key: (*cat_label_key).to_owned(),
            expanded: *expanded,
        },
        NavigatorRow::Table {
            item,
            cat_id,
            is_selected,
            connection_id,
            db_session_id,
            db_name,
            depth_pair: _,
        } => RowKind::Table {
            name: item.name.clone(),
            schema: item.schema.clone(),
            cat_id: (*cat_id).to_owned(),
            is_selected: *is_selected,
            connection_id: connection_id.clone(),
            db_session_id: db_session_id.clone(),
            db_name: db_name.clone(),
        },
        NavigatorRow::Object { obj, cat_id, .. } => RowKind::Object {
            name: obj.name.clone(),
            schema: obj.schema.clone(),
            cat_id: (*cat_id).to_owned(),
        },
        NavigatorRow::KvDb {
            connection_id,
            db_session_id,
            db_name,
            is_selected,
            ..
        } => RowKind::KvDb {
            connection_id: connection_id.clone(),
            db_session_id: db_session_id.clone(),
            db_name: db_name.clone(),
            is_selected: *is_selected,
            count: None,
        },
        NavigatorRow::DbLoading {
            owner_key,
            depth_pair: _,
        } => RowKind::DbLoading {
            owner_key: owner_key.clone(),
        },
        NavigatorRow::DbError { message, .. } => RowKind::DbError {
            message: message.clone(),
        },
        NavigatorRow::NamespaceNode {
            name,
            expanded,
            is_leaf,
            key,
            connection_id,
            db_session_id,
            ..
        } => RowKind::NamespaceNode {
            name: name.clone(),
            expanded: *expanded,
            is_leaf: *is_leaf,
            key: key.clone(),
            connection_id: connection_id.clone(),
            db_session_id: db_session_id.clone(),
        },
        NavigatorRow::EmptyGroup {
            group_name,
            depth_pair: _,
        } => RowKind::EmptyGroup {
            group_name: if group_name.is_empty() {
                None
            } else {
                Some(group_name.clone())
            },
            drop_target: false,
        },
        NavigatorRow::NoConnections { .. } => RowKind::NoConnections,
    };
    RowVm {
        kind,
        depth,
        level_depth,
    }
}
