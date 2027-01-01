//! ER node activation and menu. Only adapter-authorized read-only targets are exposed.
use crate::{
    i18n::t,
    types::Section,
    ui::{
        kit::kit,
        menu::{context_menu, Item},
    },
    AppState,
};
use datazen_ui_api::{
    native_er_catalog::{Identity, Request},
    NativeStructureTarget,
};
use rune::{el, El, PointerPress};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct State {
    nonce: u64,
    menu: Option<(NativeStructureTarget, PointerPress)>,
    // Explicit bound subtab selections, keyed by both the live ID and owner.
    // Data is the default, so only Structure needs a retained entry.
    structure_tabs: std::collections::HashMap<u32, NativeStructureTarget>,
}
impl State {
    pub(crate) fn close(&mut self) {
        self.menu = None;
    }
    pub(crate) fn forget_tab(&mut self, id: u32) {
        self.structure_tabs.remove(&id);
    }
    pub(crate) fn clear_table_views(&mut self) {
        self.structure_tabs.clear();
    }
    pub(crate) fn remember_view(
        &mut self,
        id: u32,
        target: NativeStructureTarget,
        view: crate::types::TableView,
    ) {
        if view == crate::types::TableView::Columns {
            self.structure_tabs.insert(id, target);
        } else {
            self.forget_tab(id);
        }
    }
}

fn target_scope_current(s: &AppState, database: &str, schema: &str) -> bool {
    s.active == Section::Workspace
        && s.connect_loading.is_none()
        && !s.grid.editing
        && s.grid.dirty_cells() == 0
        && s.commit_loading.is_none()
        && !super::super::query_selected(s)
        && s.er_schema
            .as_ref()
            .is_some_and(|(db, sc)| db == database && sc == schema)
}

fn valid_table_name(table: &str) -> bool {
    !table.is_empty() && !table.contains('\0')
}

pub(crate) fn target(
    s: &AppState,
    database: &str,
    schema: &str,
    table: &str,
) -> Option<NativeStructureTarget> {
    if !target_scope_current(s, database, schema) || !valid_table_name(table) {
        return None;
    }
    let (request, relation) = super::metadata::bulk_target(s, table)?;
    s.desktop
        .native_er_table_target(&request.attachment, database, schema, relation)
}

// A rendered hint is never a grant: pointer/menu actions still call target()
// against the live session. Project the hints without rechecking the complete
// attachment and rebuilding its command definitions once per node.
pub(super) fn targets<'a>(
    s: &AppState,
    database: &str,
    schema: &str,
    names: impl IntoIterator<Item = &'a str>,
) -> BTreeMap<String, NativeStructureTarget> {
    if !target_scope_current(s, database, schema) {
        return BTreeMap::new();
    }
    let Some((request, tables)) = super::metadata::bulk_targets(s) else {
        return BTreeMap::new();
    };
    let wanted: Vec<_> = names
        .into_iter()
        .filter(|name| valid_table_name(name))
        .filter_map(|name| Some((name, &tables.get(name)?.relation)))
        .collect();
    if wanted.is_empty() {
        return BTreeMap::new();
    }
    let identities: Vec<_> = wanted.iter().map(|(_, identity)| *identity).collect();
    let Some(projected) =
        s.desktop
            .native_er_table_targets(&request.attachment, database, schema, &identities)
    else {
        return BTreeMap::new();
    };
    authorized_targets(request, wanted, projected)
}

fn authorized_targets(
    request: &Request,
    wanted: Vec<(&str, &Identity)>,
    projected: Vec<Option<NativeStructureTarget>>,
) -> BTreeMap<String, NativeStructureTarget> {
    if wanted.len() != projected.len() {
        return BTreeMap::new();
    }
    wanted
        .into_iter()
        .zip(projected)
        .filter_map(|((name, identity), target)| {
            let target = target?;
            (target.connection == request.attachment.connection
                && target.session == request.attachment.generation
                && target.database == request.database
                && target.schema == request.display_schema
                && identity.database == request.database
                && identity.table == name
                && target.table == identity.table)
                .then(|| (name.to_owned(), target))
        })
        .collect()
}
pub(crate) fn open_primary(s: &mut AppState, owner: &NativeStructureTarget) {
    if !s.database_row_er_foreground()
        || active(s)
        || target(s, &owner.database, &owner.schema, &owner.table).as_ref() != Some(owner)
    {
        return;
    }
    // Table display titles can repeat. Reuse only the exact bound identity
    // and an actual live table tab, never a same-titled unbound workspace tab.
    let existing = s
        .tabs
        .tabs()
        .iter()
        .find(|tab| {
            tab.kind == datazen_ui_api::TabKind::Table
                && s.bound_table_tabs.get(&tab.id) == Some(owner)
        })
        .map(|tab| tab.id);
    if let Some(id) = existing {
        use crate::types::TableView;
        s.table_view = if s.er_open_menu.structure_tabs.get(&id) == Some(owner) {
            TableView::Columns
        } else {
            TableView::Data
        };
        s.select_tab(id);
    } else {
        s.open_bound_table_tab(owner.clone());
    }
}

pub(crate) fn bind_target(owner: NativeStructureTarget, node: El) -> El {
    node.on_secondary_press(move |s: &mut AppState, point, _| {
        if target(s, &owner.database, &owner.schema, &owner.table).as_ref() != Some(&owner) {
            return;
        }
        s.er_open_menu.nonce = s.er_open_menu.nonce.wrapping_add(1);
        s.er_open_menu.menu = Some((owner.clone(), point));
    })
}
pub(crate) fn active(s: &AppState) -> bool {
    s.er_open_menu.menu.as_ref().is_some_and(|(owner, _)| {
        target(s, &owner.database, &owner.schema, &owner.table).as_ref() == Some(owner)
    })
}
fn owns_database_menu(s: &AppState, owner: &NativeStructureTarget, nonce: u64, epoch: u64) -> bool {
    s.database_row_er_foreground()
        && s.er_graph_epoch == epoch
        && s.er_open_menu.nonce == nonce
        && s.er_open_menu
            .menu
            .as_ref()
            .is_some_and(|(shown, _)| shown == owner)
        && target(s, &owner.database, &owner.schema, &owner.table).as_ref() == Some(owner)
}

pub(crate) fn mount(s: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !active(s) {
        return;
    }
    let Some((owner, point)) = &s.er_open_menu.menu else {
        return;
    };
    let owner = owner.clone();
    let nonce = s.er_open_menu.nonce;
    let open_owner = owner.clone();
    let mut menu = context_menu::<AppState>(
        "er-open-table",
        el().size(0.0, 0.0).a11y_hidden(),
        Some(*point),
    )
    .item(Item::new(t("schemaTree.openTable")).on_select(move |s| {
        if !active(s) || s.er_open_menu.nonce != nonce {
            return;
        }
        s.open_bound_table_tab(open_owner.clone());
    }));
    if s.database_row_er_foreground() {
        let epoch = s.er_graph_epoch;
        let copy_owner = owner.clone();
        menu = menu
            .item(Item::new(t("common.copyName")).on_select_tx(move |s, tx| {
                if owns_database_menu(s, &copy_owner, nonce, epoch) {
                    tx.copy(copy_owner.table.clone());
                }
            }))
            .item(Item::new(t("erDiagram.focusTable")).on_select(move |s| {
                if !owns_database_menu(s, &owner, nonce, epoch) {
                    return;
                }
                if let Some((_, relation)) = super::metadata::bulk_target(s, &owner.table) {
                    s.focus_database_er_table(relation.clone());
                }
            }));
    }
    let _ = menu
        .on_close(move |s| {
            if s.er_open_menu.nonce == nonce {
                s.er_open_menu.close();
            }
        })
        .build(kit(dark), layer);
}

#[cfg(test)]
mod tests;
