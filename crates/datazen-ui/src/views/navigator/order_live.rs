//! Mounted connection drag and pin actions. Drawn rects follow the scroll
//! viewport, while the shared drag machine decides the intended move.

use super::navigator_tree_row::RowKind;
use super::types::NavigatorRow;
use super::use_connection_drag::{ConnectionDragMachine, DragConnectionSnapshot, DragEffect};
use crate::{types::Section, AppState};
use datazen_ui_api::native_connection_folders::{
    NativeFolderOutcome, NativeFolderView, NativeNavigatorEdit, NativeNavigatorEntry,
};
use datazen_ui_api::{PINNED_GROUP_KEY, RECENT_GROUP_KEY};
use rune::{Drag, El, Live, Phase};
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct DragState {
    machine: ConnectionDragMachine,
    gesture: Option<Gesture>,
    ghost: Option<Ghost>,
    suppress_press: Option<String>,
}

struct Ghost {
    spec: super::utils::DragGhostSpec,
    offset: [f32; 2],
    position: [f32; 2],
}

struct Gesture {
    targets: Rc<Targets>,
    inventory: NativeFolderView,
    connections: Vec<DragConnectionSnapshot>,
    source: String,
    section: Section,
    query: String,
}

pub(super) fn entries(state: &AppState) -> &[NativeNavigatorEntry] {
    state
        .native_folders
        .view
        .as_ref()
        .and_then(|view| view.navigator.as_deref())
        .unwrap_or_default()
}

pub(crate) fn apply(state: &mut AppState, expected: &NativeFolderView, edit: &NativeNavigatorEdit) {
    let Some(port) = state.desktop.native_connection_folders() else {
        return;
    };
    let result = port.edit_navigator(expected, edit);
    if result.is_err() {
        state.desktop_error = Some(crate::i18n::t("common.operationFailed").into());
    }
    super::folder_live::refresh(state);
    if matches!(result, Ok(NativeFolderOutcome::Applied)) {
        let positions: std::collections::HashMap<_, _> = entries(state)
            .iter()
            .enumerate()
            .map(|(i, entry)| (entry.id.clone(), i))
            .collect();
        if let Some(profiles) = state.desktop_connections.as_mut() {
            profiles.sort_by_key(|p| positions.get(&p.id).copied().unwrap_or(usize::MAX));
        }
        state.navigator_saved_delete.inventory_reloaded();
    }
}

fn can_drag(state: &AppState) -> bool {
    matches!(state.active, Section::Connections | Section::Workspace)
        && !state.navigator_hidden
        && !state.connection_dialog_open
        && !state.import_dialog_open
        && state.connect_loading.is_none()
}

#[derive(Clone, PartialEq, Eq)]
enum Target {
    Row { id: String, section: String },
    Group { name: String, empty: bool },
    Section(String),
}

impl Target {
    fn from_row(row: &NavigatorRow) -> Option<Self> {
        match row {
            NavigatorRow::Connection {
                id, section_group, ..
            } => Some(Self::Row {
                id: id.clone(),
                section: section_group.clone(),
            }),
            NavigatorRow::Group { group_name, .. }
            | NavigatorRow::EmptyGroup { group_name, .. }
                if group_name != PINNED_GROUP_KEY && group_name != RECENT_GROUP_KEY =>
            {
                Some(Self::Group {
                    name: group_name.clone(),
                    empty: matches!(row, NavigatorRow::EmptyGroup { .. }),
                })
            }
            NavigatorRow::Section { section, .. } => Some(Self::Section((*section).into())),
            _ => None,
        }
    }
}

pub(super) struct Targets {
    pub(super) viewport: Live<[f32; 4]>,
    rows: Vec<Option<(Target, Live<[f32; 4]>)>>,
}

impl Targets {
    pub(super) fn new(state: &AppState, rows: &[NavigatorRow]) -> Option<Rc<Self>> {
        if !can_drag(state) || entries(state).is_empty() {
            return None;
        }
        // Keep Rune's drawn rect bindings alive across commits during the drag.
        // A reordered tree must get fresh bindings, never another row's bounds.
        if let Some(gesture) = &state.navigator_order_drag.gesture {
            let targets = &gesture.targets;
            if targets.rows.len() == rows.len()
                && targets.rows.iter().zip(rows).all(|(old, row)| {
                    old.as_ref().map(|(target, _)| target) == Target::from_row(row).as_ref()
                })
            {
                return Some(targets.clone());
            }
        }
        Some(Rc::new(Self {
            viewport: Live::new([0.0; 4]),
            rows: rows
                .iter()
                .map(|row| Target::from_row(row).map(|target| (target, Live::new([0.0; 4]))))
                .collect(),
        }))
    }

    pub(super) fn bind(self: &Rc<Self>, el: El, index: usize) -> El {
        let Some((target, rect)) = &self.rows[index] else {
            return el;
        };
        let el = el.drawn_rect_into(rect);
        let Target::Row { id, .. } = target else {
            return el;
        };
        let id = id.clone();
        let targets = Rc::clone(self);
        el.on_drag(move |s: &mut AppState, drag, _| targets.update(s, index, &id, drag))
    }

    fn at(&self, point: [f32; 2]) -> Option<(&Target, [f32; 4])> {
        if !contains(self.viewport.get(), point) {
            return None;
        }
        self.rows
            .iter()
            .rev()
            .flatten()
            .find_map(|(target, handle)| {
                let rect = handle.get();
                contains(rect, point).then_some((target, rect))
            })
    }

    fn update(self: &Rc<Self>, state: &mut AppState, index: usize, source: &str, drag: &Drag) {
        if !can_drag(state) || drag.cancelled() {
            state.navigator_order_drag = DragState::default();
            return;
        }
        let point = drag.window_point();
        if drag.phase == Phase::Down {
            state.navigator_order_drag = DragState {
                gesture: gesture(state, source, self.clone()),
                ..DragState::default()
            };
            return;
        }

        let state_drag = &mut state.navigator_order_drag;
        let Some(gesture) = state_drag.gesture.as_ref() else {
            return;
        };
        if gesture.source != source
            || gesture.section != state.active
            || gesture.query != state.navigator_filter.text
        {
            state.navigator_order_drag = DragState::default();
            return;
        }
        if state_drag.machine.drag_conn_id().is_none() {
            if drag.phase == Phase::Up {
                state.navigator_order_drag = DragState::default();
                return;
            }
            if drag.dx.hypot(drag.dy) < 4.0 {
                return;
            }
            for effect in state_drag.machine.drag_start(source, &gesture.connections) {
                if let DragEffect::ShowDragGhost {
                    label,
                    offset_x,
                    offset_y,
                } = effect
                {
                    state_drag.ghost = Some(Ghost {
                        spec: super::utils::create_drag_ghost(&label),
                        offset: [offset_x, offset_y],
                        position: point,
                    });
                }
            }
        }

        let target = self.at(point);
        let machine = &mut state_drag.machine;
        if let Some(ghost) = state_drag.ghost.as_mut() {
            ghost.position = [point[0] - ghost.offset[0], point[1] - ghost.offset[1]];
        }
        machine.set_drop_target(None);
        machine.set_group_drop_target(None);
        match target {
            Some((Target::Row { id, section }, [_, top, _, height])) => {
                // Search flattens the render. Retain the anchor's actual
                // storage group when the user drops on a search result.
                let group = if gesture.query.trim().is_empty() {
                    section.as_str()
                } else {
                    gesture
                        .connections
                        .iter()
                        .find(|entry| &entry.id == id)
                        .and_then(|entry| entry.group.as_deref())
                        .unwrap_or_default()
                };
                machine.drag_over(id, Some(group), point[1], top, height);
            }
            Some((Target::Group { name, empty }, _)) => {
                machine.group_drag_over(name, *empty);
            }
            Some((Target::Section(section), _)) => {
                machine.section_drag_over(section);
            }
            None => {}
        }
        if drag.phase != Phase::Up {
            return;
        }
        let effects = match target {
            Some((Target::Group { name, .. }, _)) => {
                machine.group_drop(None, name, &gesture.connections)
            }
            Some((Target::Row { .. }, _)) => machine.drop(None, &gesture.connections),
            Some((Target::Section(_), _)) => machine.section_drop(),
            None => None,
        };
        let edit = effects.and_then(|effects| move_edit(gesture, effects));
        let inventory = gesture.inventory.clone();
        // Rune can also send a press for a drag released inside its source.
        let suppress_press = self.rows[index]
            .as_ref()
            .filter(|(_, handle)| contains(handle.get(), point))
            .map(|_| source.to_owned());
        state.navigator_order_drag = DragState {
            suppress_press,
            ..Default::default()
        };
        if let Some(edit) = edit {
            apply(state, &inventory, &edit);
        }
    }
}

fn contains([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

fn gesture(state: &AppState, id: &str, targets: Rc<Targets>) -> Option<Gesture> {
    let inventory = state.native_folders.view.clone()?;
    let profiles = state.visible_connections();
    let by_id: std::collections::HashMap<_, _> =
        profiles.iter().map(|p| (p.id.as_str(), p)).collect();
    let ordered = inventory.navigator.as_ref()?;
    if !ordered.iter().any(|entry| entry.id == id) || !by_id.contains_key(id) {
        return None;
    }
    let connections = ordered
        .iter()
        .map(|entry| DragConnectionSnapshot {
            id: entry.id.clone(),
            name: by_id
                .get(entry.id.as_str())
                .map(|p| p.name.clone())
                .unwrap_or_default(),
            group: entry.group.clone(),
        })
        .collect();
    Some(Gesture {
        targets,
        inventory,
        connections,
        source: id.into(),
        section: state.active,
        query: state.navigator_filter.text.clone(),
    })
}

fn move_edit(gesture: &Gesture, effects: Vec<DragEffect>) -> Option<NativeNavigatorEdit> {
    let source = gesture
        .connections
        .iter()
        .find(|entry| entry.id == gesture.source)?;
    let mut group = source.group.clone();
    let mut move_group = false;
    let mut ordered_ids = None;
    for effect in effects {
        match effect {
            DragEffect::MoveConnectionToGroup { group: next, .. }
            | DragEffect::SaveConnectionGroup { group: next, .. } => {
                group = next;
                move_group = true;
            }
            DragEffect::ReorderConnections { ordered_ids: next } => ordered_ids = Some(next),
            _ => {}
        }
    }
    (move_group || ordered_ids.is_some()).then(|| NativeNavigatorEdit::Move {
        id: source.id.clone(),
        group,
        ordered_ids,
    })
}

pub(super) fn suppresses_press(state: &mut AppState, id: &str) -> bool {
    state.navigator_order_drag.suppress_press.take().as_deref() == Some(id)
}

pub(super) fn mark_row(state: &AppState, kind: &mut RowKind) {
    let machine = &state.navigator_order_drag.machine;
    match kind {
        RowKind::Connection {
            id,
            section_group,
            drop_before,
            drop_after,
            ..
        } => {
            let section = section_group.as_deref().unwrap_or_default();
            if section == PINNED_GROUP_KEY || section == RECENT_GROUP_KEY {
                return;
            }
            if let Some(target) = machine.drop_target().filter(|target| {
                target.id == *id
                    && (!state.navigator_filter.text.trim().is_empty()
                        || target.target_group.as_deref().unwrap_or_default() == section)
            }) {
                *drop_before = target.before;
                *drop_after = !target.before;
            }
        }
        RowKind::Group {
            group_name,
            drop_target,
            ..
        } => {
            *drop_target = machine
                .group_drop_target()
                .is_some_and(|target| !target.empty && target.group_name == *group_name);
        }
        RowKind::EmptyGroup {
            group_name,
            drop_target,
            ..
        } => {
            *drop_target = machine.group_drop_target().is_some_and(|target| {
                target.empty && target.group_name == group_name.as_deref().unwrap_or_default()
            });
        }
        _ => {}
    }
}

pub(crate) fn ghost(state: &AppState, dark: bool) -> Option<El> {
    let Ghost {
        spec: ghost,
        position: [x, y],
        ..
    } = state.navigator_order_drag.ghost.as_ref()?;
    if !can_drag(state) {
        return None;
    }
    let c = crate::ui::theme::colors(dark);
    Some(
        rune::row()
            .key(ghost.id)
            .absolute(*x, *y)
            .radius(ghost.radius)
            .px(ghost.padding.1)
            .py(ghost.padding.0)
            .fill(c.surface_raised)
            .border(1.0, c.edge)
            .a11y_hidden()
            .child(
                rune::text(ghost.label.clone())
                    .font(rune::TextStyle::new(ghost.font_size, 500.0))
                    .color(c.fg),
            ),
    )
}
