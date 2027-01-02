//! Pure models, tree builders and host port for the privilege view.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub use datazen_ui_api::PrivilegeGrant as PrivilegeGrantVm;

/// React `ViewMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    ByUser,
    ByObject,
}

/// A tree node used by both views: a label at a depth with optional count and
/// an optional list of privilege leaves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivilegeNode {
    pub key: String,
    pub label: String,
    pub depth: usize,
    pub count: Option<usize>,
    /// Leaves: (privilege, optional revoke target database/object).
    pub leaves: Vec<(String, Option<String>)>,
    pub children: Vec<PrivilegeNode>,
    /// Default-open rule from React (`users.length <= 5`, `userEntries <= 3`).
    pub default_open: bool,
}

/// Sort the authoritative grant fields by the two existing display orders.
/// Intermediate keys and privilege strings borrow the receipt; the final
/// render nodes are the only owned string projection. The per-user count
/// includes every original grant, even when duplicate leaves are folded.
type LeafGroups<'a> = BTreeMap<&'a str, Vec<&'a str>>;
type SchemaGroups<'a> = BTreeMap<&'a str, LeafGroups<'a>>;
type DatabaseGroups<'a> = BTreeMap<&'a str, SchemaGroups<'a>>;
type PrivilegeGroups<'a> = BTreeMap<&'a str, (usize, DatabaseGroups<'a>)>;

fn group_grants(grants: &[PrivilegeGrantVm], by_user: bool) -> PrivilegeGroups<'_> {
    let mut tree = PrivilegeGroups::new();
    for grant in grants {
        let schema = grant.object_schema.as_deref().unwrap_or("*");
        let table = if grant.object_name.is_empty() {
            "*"
        } else {
            grant.object_name.as_str()
        };
        let db = if schema == "*" && table == "*" {
            "*"
        } else {
            "current"
        };
        let user = grant.grantee.as_str();
        let [head, second, third, fourth] = if by_user {
            [user, db, schema, table]
        } else {
            [db, schema, table, user]
        };
        let (count, groups) = tree.entry(head).or_default();
        *count += 1;
        let leaves = groups
            .entry(second)
            .or_default()
            .entry(third)
            .or_default()
            .entry(fourth)
            .or_default();
        let privilege = grant.privilege.as_str();
        if !leaves.contains(&privilege) {
            leaves.push(privilege);
        }
    }
    tree
}

fn database_label(key: &str) -> String {
    if key == "*" {
        "privileges.roleLevel"
    } else {
        "privileges.currentDb"
    }
    .to_owned()
}

/// React `buildUserTree` + the sorted user list, folded into render nodes.
pub fn build_user_tree(grants: &[PrivilegeGrantVm]) -> Vec<PrivilegeNode> {
    let tree = group_grants(grants, true);
    let default_open = tree.len() <= 5;
    tree.into_iter()
        .map(|(user, (count, databases))| {
            let children = databases
                .into_iter()
                .map(|(db_key, schemas)| PrivilegeNode {
                    key: format!("db-{db_key}"),
                    label: database_label(db_key),
                    depth: 1,
                    count: None,
                    leaves: Vec::new(),
                    children: schemas
                        .into_iter()
                        .map(|(schema, tables)| schema_node(schema, tables, 2))
                        .collect(),
                    default_open: true,
                })
                .collect();
            PrivilegeNode {
                key: format!("user-{user}"),
                label: user.to_owned(),
                depth: 0,
                count: Some(count),
                leaves: Vec::new(),
                children,
                default_open,
            }
        })
        .collect()
}

fn schema_node(schema: &str, tables: LeafGroups<'_>, depth: usize) -> PrivilegeNode {
    if schema == "*" {
        return PrivilegeNode {
            key: "role-level".to_owned(),
            label: "privileges.roleLevel".to_owned(),
            depth,
            count: None,
            leaves: tables
                .into_values()
                .flatten()
                .map(|p| (p.to_owned(), None))
                .collect(),
            children: Vec::new(),
            default_open: false,
        };
    }
    if tables.len() == 1 && tables.contains_key("*") {
        return PrivilegeNode {
            key: format!("schema-{schema}"),
            label: schema.to_owned(),
            depth,
            count: None,
            leaves: tables
                .into_values()
                .flatten()
                .map(|p| (p.to_owned(), Some(schema.to_owned())))
                .collect(),
            children: Vec::new(),
            default_open: true,
        };
    }
    let count = tables.len();
    let children = tables
        .into_iter()
        .map(|(table, privileges)| PrivilegeNode {
            key: format!("table-{table}"),
            label: if table == "*" {
                "privileges.allTables"
            } else {
                table
            }
            .to_owned(),
            depth: depth + 1,
            count: None,
            leaves: privileges
                .into_iter()
                .map(|p| (p.to_owned(), Some(table.to_owned())))
                .collect(),
            children: Vec::new(),
            default_open: false,
        })
        .collect();
    PrivilegeNode {
        key: format!("schema-{schema}"),
        label: schema.to_owned(),
        depth,
        count: Some(count),
        leaves: Vec::new(),
        children,
        default_open: true,
    }
}

/// React `buildObjectTree`, folded into render nodes.
pub fn build_object_tree(grants: &[PrivilegeGrantVm]) -> Vec<PrivilegeNode> {
    group_grants(grants, false)
        .into_iter()
        .map(|(db_key, (_, schemas))| {
            let schema_children = schemas
                .into_iter()
                .map(|(schema, tables)| {
                    let children: Vec<PrivilegeNode> = tables
                        .into_iter()
                        .map(|(table, users)| {
                            let object = if table == "*" { schema } else { table };
                            let user_children: Vec<PrivilegeNode> = users
                                .into_iter()
                                .map(|(user, privileges)| PrivilegeNode {
                                    key: format!("user-{user}"),
                                    label: user.to_owned(),
                                    depth: 3,
                                    count: None,
                                    leaves: privileges
                                        .into_iter()
                                        .map(|p| (p.to_owned(), Some(object.to_owned())))
                                        .collect(),
                                    children: Vec::new(),
                                    default_open: false,
                                })
                                .collect();
                            let default_open = user_children.len() <= 3;
                            PrivilegeNode {
                                key: format!("table-{table}"),
                                label: table.to_owned(),
                                depth: 2,
                                count: Some(user_children.len()),
                                leaves: Vec::new(),
                                children: user_children,
                                default_open,
                            }
                        })
                        .collect();
                    PrivilegeNode {
                        key: format!("schema-{schema}"),
                        label: schema.to_owned(),
                        depth: 1,
                        count: Some(children.len()),
                        leaves: Vec::new(),
                        children,
                        default_open: true,
                    }
                })
                .collect();
            PrivilegeNode {
                key: format!("db-{db_key}"),
                label: database_label(db_key),
                depth: 0,
                count: None,
                leaves: Vec::new(),
                children: schema_children,
                default_open: true,
            }
        })
        .collect()
}

/// Every host command the privilege view can request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrivilegeAction {
    Load,
    SetViewMode(ViewMode),
    ToggleNode(Vec<String>),
    Grant {
        username: String,
        database: String,
        privileges: Vec<String>,
    },
    RevokeTable(PrivilegeGrantVm),
    DropUser(String),
    DismissError,
    SelectAllPrivileges,
    DeselectAllPrivileges,
    ToggleGrantPrivilege(String),
    OpenGrantDialog(Option<String>),
    CloseGrantDialog,
}

crate::state_macros::state_with_defaults! {
    pub struct PrivilegeHostPort<S> {
        pub on_action: Option<Rc<dyn Fn(&mut S, PrivilegeAction) + 'static>>,
    }
}

impl<S: 'static> PrivilegeHostPort<S> {
    pub fn emit(&self, state: &mut S, action: PrivilegeAction) {
        if let Some(on_action) = &self.on_action {
            on_action(state, action);
        }
    }
}

crate::state_macros::state_with_defaults! {
    /// The view's state slice (React's `useState` values).
    #[derive(Clone, Debug)]
    pub struct PrivilegeVm {
        pub database: Option<String>,
        pub grants: Vec<PrivilegeGrantVm>,
        pub loading: bool,
        pub error: Option<String>,
        pub view_mode: ViewMode = ViewMode::ByUser,
        pub running: bool,
        pub action_error: Option<String>,
        pub show_grant: bool,
        /// Whether the connection declares the `drop_user` command.
        pub supports_drop_user: bool,
        pub revoke_table_privilege: bool,
        pub expanded: BTreeSet<Vec<String>> = BTreeSet::new(),
    }
}

impl PrivilegeVm {
    pub fn tree(&self) -> Vec<PrivilegeNode> {
        match self.view_mode {
            ViewMode::ByUser => build_user_tree(&self.grants),
            ViewMode::ByObject => build_object_tree(&self.grants),
        }
    }

    pub fn reset_expansion(&mut self) {
        fn defaults(
            nodes: &[PrivilegeNode],
            path: &mut Vec<String>,
            expanded: &mut BTreeSet<Vec<String>>,
        ) {
            for node in nodes {
                path.push(node.key.clone());
                if node.default_open {
                    expanded.insert(path.clone());
                }
                defaults(&node.children, path, expanded);
                path.pop();
            }
        }

        let nodes = self.tree();
        self.expanded.clear();
        defaults(&nodes, &mut Vec::new(), &mut self.expanded);
    }

    /// React `uniqueGrantees` — sorted distinct grantees for the grant dialog.
    // pure rule; pinned by the privilege tests.
    pub fn unique_grantees(&self) -> Vec<String> {
        let mut users: Vec<String> = self.grants.iter().map(|g| g.grantee.clone()).collect();
        users.sort();
        users.dedup();
        users
    }
}
