
use super::types::NavigatorRow;

pub const TREE_TOP_LEVEL: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualTreeItemAria {
    pub role: &'static str,
    pub level: usize,
    pub expanded: Option<bool>,
}

pub fn aria_level_of(row: &NavigatorRow) -> usize {
    row.level_depth() + TREE_TOP_LEVEL
}

pub fn navigator_row_aria(row: &NavigatorRow) -> Option<VirtualTreeItemAria> {
    if is_decoration(row) {
        return None;
    }
    let level = match row {
        NavigatorRow::Section { .. } | NavigatorRow::Group { .. } => TREE_TOP_LEVEL,
        _ => aria_level_of(row),
    };
    Some(VirtualTreeItemAria {
        role: "treeitem",
        level,
        expanded: aria_expanded(row),
    })
}

pub fn is_decoration(row: &NavigatorRow) -> bool {
    matches!(
        row,
        NavigatorRow::EmptyGroup { .. } | NavigatorRow::NoConnections { .. }
    )
}

pub fn aria_expanded(row: &NavigatorRow) -> Option<bool> {
    match row {
        NavigatorRow::Connection { .. } => connection_expanded_state(row),
        NavigatorRow::Section { expanded, .. }
        | NavigatorRow::Group { expanded, .. }
        | NavigatorRow::Db { expanded, .. }
        | NavigatorRow::Schema { expanded, .. }
        | NavigatorRow::Category { expanded, .. }
        | NavigatorRow::NamespaceNode {
            expanded,
            is_leaf: false,
            ..
        } => Some(*expanded),
        _ => None,
    }
}

pub fn connection_expanded_state(row: &NavigatorRow) -> Option<bool> {
    let NavigatorRow::Connection {
        status, expanded, ..
    } = row
    else {
        return None;
    };
    if status == "connected" || status == "connecting" {
        Some(*expanded)
    } else {
        None
    }
}

pub fn is_navigator_branch(row: &NavigatorRow) -> bool {
    match row {
        NavigatorRow::Section { .. }
        | NavigatorRow::Group { .. }
        | NavigatorRow::Connection { .. }
        | NavigatorRow::Db { .. }
        | NavigatorRow::Schema { .. }
        | NavigatorRow::Category { .. } => true,
        NavigatorRow::NamespaceNode { is_leaf, .. } => !is_leaf,
        _ => false,
    }
}

pub fn indent_of(row: &NavigatorRow) -> f32 {
    row.depth() as f32 * 12.0
}

pub fn searched(row: &NavigatorRow) -> NavigatorRow {
    let mut next = row.clone();
    if !is_decoration(row) && row.depth() >= super::utils::CONNECTION_CHILD_DEPTH {
        next.set_level_depth(row.level_depth().saturating_sub(1));
    }
    next
}
