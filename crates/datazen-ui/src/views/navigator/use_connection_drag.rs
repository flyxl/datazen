
use crate::views::navigator::build_flat_rows::deps::locator::{PINNED_GROUP_KEY, RECENT_GROUP_KEY};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionDropTarget {
    pub id: String,
    pub before: bool,
    pub target_group: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupDropTarget {
    pub group_name: String,
    pub empty: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragFeedback {
    AllowMove,
    RejectNone,
    Ignore,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragConnectionSnapshot {
    pub id: String,
    pub name: String,
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DragEffect {
    SetDragPayload { conn_id: String },
    ShowDragGhost {
        label: String,
        offset_x: f32,
        offset_y: f32,
    },
    HideDragGhost,
    MoveConnectionToGroup {
        conn_id: String,
        group: Option<String>,
    },
    SaveConnectionGroup {
        conn_id: String,
        group: Option<String>,
    },
    ReorderConnections { ordered_ids: Vec<String> },
    FetchConnections,
    EmitConnectionsChanged,
}

#[derive(Default)]
pub struct ConnectionDragMachine {
    drag_conn_id: Option<String>,
    drop_target: Option<ConnectionDropTarget>,
    group_drop_target: Option<GroupDropTarget>,
}

impl ConnectionDragMachine {
    pub fn drag_start(
        &mut self,
        conn_id: &str,
        connections: &[DragConnectionSnapshot],
    ) -> Vec<DragEffect> {
        self.drag_conn_id = Some(conn_id.to_owned());
        let label = connections
            .iter()
            .find(|c| c.id == conn_id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| conn_id.to_owned());
        vec![
            DragEffect::SetDragPayload {
                conn_id: conn_id.to_owned(),
            },
            DragEffect::ShowDragGhost {
                label,
                offset_x: 16.0,
                offset_y: 14.0,
            },
        ]
    }

    crate::state_macros::getters! {
        pub drag_conn_id: Option<&str> => as_deref;
        pub drop_target: Option<&ConnectionDropTarget> => as_ref;
        pub group_drop_target: Option<&GroupDropTarget> => as_ref;
    }

    pub fn set_drop_target(&mut self, target: Option<ConnectionDropTarget>) {
        self.drop_target = target;
    }

    pub fn set_group_drop_target(&mut self, target: Option<GroupDropTarget>) {
        self.group_drop_target = target;
    }

    fn dragged_connection_id(&self, transfer: Option<&str>) -> Option<String> {
        self.drag_conn_id
            .clone()
            .or_else(|| transfer.map(str::to_owned))
    }

    pub fn drag_over(
        &mut self,
        target_id: &str,
        target_section_group: Option<&str>,
        cursor_y: f32,
        target_top: f32,
        target_height: f32,
    ) -> DragFeedback {
        let dragging = self
            .drag_conn_id
            .as_deref()
            .is_some_and(|id| id != target_id);
        if !dragging {
            self.drop_target = None;
            return DragFeedback::Ignore;
        }
        self.group_drop_target = None;
        if target_section_group == Some(RECENT_GROUP_KEY)
            || target_section_group == Some(PINNED_GROUP_KEY)
        {
            self.drop_target = None;
            return DragFeedback::RejectNone;
        }
        let mid_y = target_top + target_height / 2.0;
        let before = cursor_y < mid_y;
        let next = ConnectionDropTarget {
            id: target_id.to_owned(),
            before,
            target_group: target_section_group.map(str::to_owned),
        };
        if self.drop_target.as_ref() != Some(&next) {
            self.drop_target = Some(next);
        }
        DragFeedback::AllowMove
    }

    pub fn drag_leave_row(&mut self) {}

    pub fn group_drag_leave(&mut self) {}

    pub fn drag_end(&mut self) -> Vec<DragEffect> {
        self.drag_conn_id = None;
        self.drop_target = None;
        self.group_drop_target = None;
        vec![DragEffect::HideDragGhost]
    }

    pub fn group_drag_over(&mut self, group_name: &str, empty: bool) -> DragFeedback {
        if self.drag_conn_id.is_none() {
            return DragFeedback::Ignore;
        }
        self.drop_target = None;
        let next = GroupDropTarget {
            group_name: group_name.to_owned(),
            empty,
        };
        if self.group_drop_target.as_ref() != Some(&next) {
            self.group_drop_target = Some(next);
        }
        DragFeedback::AllowMove
    }

    pub fn group_drop(
        &mut self,
        transfer_conn_id: Option<&str>,
        group_name: &str,
        connections: &[DragConnectionSnapshot],
    ) -> Option<Vec<DragEffect>> {
        let conn_id = self.dragged_connection_id(transfer_conn_id)?;
        if !connections.iter().any(|c| c.id == conn_id) {
            return None;
        }
        let group = if group_name.is_empty() {
            None
        } else {
            Some(group_name.to_owned())
        };
        self.drag_conn_id = None;
        self.drop_target = None;
        self.group_drop_target = None;
        Some(vec![
            DragEffect::MoveConnectionToGroup { conn_id, group },
            DragEffect::FetchConnections,
            DragEffect::EmitConnectionsChanged,
        ])
    }

    pub fn section_drag_over(&mut self, section: &str) -> DragFeedback {
        if self.drag_conn_id.is_none() {
            return DragFeedback::Ignore;
        }
        if section == "recent" || section == "pinned" {
            return DragFeedback::RejectNone;
        }
        DragFeedback::Ignore
    }

    pub fn section_drop(&mut self) -> Option<Vec<DragEffect>> {
        if self.drag_conn_id.is_none() {
            return None;
        }
        self.drop_target = None;
        self.group_drop_target = None;
        Some(Vec::new())
    }

    pub fn drop(
        &mut self,
        transfer_conn_id: Option<&str>,
        connections: &[DragConnectionSnapshot],
    ) -> Option<Vec<DragEffect>> {
        let source_id = self.dragged_connection_id(transfer_conn_id)?;
        let Some(target) = self.drop_target.clone() else {
            return Some(self.drag_end());
        };

        let ids: Vec<&str> = connections.iter().map(|c| c.id.as_str()).collect();
        let from_index = ids.iter().position(|id| *id == source_id);
        let to_index = ids.iter().position(|id| *id == target.id);
        let from_index = match (from_index, to_index) {
            (Some(from), Some(to)) if from != to => from,
            _ => return Some(self.drag_end()),
        };

        let mut reordered: Vec<String> = ids.into_iter().map(str::to_owned).collect();
        reordered.remove(from_index);
        let target_pos = reordered
            .iter()
            .position(|id| *id == target.id)
            .unwrap_or(0);
        let insert_at = if target.before {
            target_pos
        } else {
            target_pos + 1
        };
        reordered.insert(insert_at, source_id.clone());

        let source_conn = connections.iter().find(|c| c.id == source_id);
        let mut effects = Vec::new();
        if let Some(conn) = source_conn {
            let target_group = target.target_group.clone();
            let current = conn.group.clone().unwrap_or_default();
            if target_group.is_some() && current != target_group.clone().unwrap_or_default() {
                effects.push(DragEffect::SaveConnectionGroup {
                    conn_id: source_id.clone(),
                    group: target_group.filter(|g| !g.is_empty()),
                });
            }
        }
        effects.push(DragEffect::ReorderConnections {
            ordered_ids: reordered,
        });
        effects.push(DragEffect::FetchConnections);
        effects.push(DragEffect::EmitConnectionsChanged);

        effects.extend(self.drag_end());
        Some(effects)
    }
}
