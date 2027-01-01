//! The immutable relation-only snapshot captured by an actual search session.
//! Sort its positions once; changing the query only borrows the needed hits.
use std::{cmp::Ordering, collections::HashMap};

use datazen_ui_api::{Catalog, ConnectionProfile, DatabaseNode, NativeRelationKind, SchemaNode};

const MAX_RESULTS: usize = 100;

#[derive(Clone, Copy)]
struct Position {
    database: usize,
    schema: usize,
    relation: usize,
    view: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Relation<'a> {
    pub(super) database: &'a str,
    pub(super) schema: &'a str,
    pub(super) name: &'a str,
    pub(super) kind: NativeRelationKind,
}

impl Position {
    fn relation(self, catalog: &Catalog) -> Option<Relation<'_>> {
        let database = catalog.databases.get(self.database)?;
        let schema = database.schemas.get(self.schema)?;
        let (names, kind) = if self.view {
            (&schema.views, NativeRelationKind::View)
        } else {
            (&schema.tables, NativeRelationKind::Table)
        };
        Some(Relation {
            database: &database.name,
            schema: &schema.name,
            name: names.get(self.relation)?,
            kind,
        })
    }
}

pub(super) struct SearchIndex {
    snapshot: Catalog,
    order: Vec<Position>,
    pub(super) connection_name: Option<String>,
    engine: String,
}

impl Default for SearchIndex {
    fn default() -> Self {
        Self {
            snapshot: Catalog {
                databases: Vec::new(),
            },
            order: Vec::new(),
            connection_name: None,
            engine: String::new(),
        }
    }
}

fn representable(value: &str) -> bool {
    !value.is_empty() && value.trim() == value
}

fn ascii_cmp(a: &str, b: &str) -> Ordering {
    a.bytes()
        .map(|byte| byte.to_ascii_lowercase())
        .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
}

impl SearchIndex {
    pub(super) fn capture(catalog: &Catalog, profile: Option<&ConnectionProfile>) -> Self {
        // Count all raw occurrences, including invalid labels, hidden schemas
        // and table/view collisions. Only an exact unique raw name can open
        // via the existing Navigator relation route.
        let mut counts = HashMap::<&str, usize>::new();
        for schema in catalog
            .databases
            .iter()
            .flat_map(|database| &database.schemas)
        {
            for name in schema.tables.iter().chain(&schema.views) {
                *counts.entry(name).or_default() += 1;
            }
        }
        let unique_names = |names: &[String]| {
            names
                .iter()
                .filter(|name| representable(name) && counts.get(name.as_str()) == Some(&1))
                .cloned()
                .collect::<Vec<_>>()
        };
        let mut snapshot = Catalog {
            databases: Vec::new(),
        };
        let mut order = Vec::new();
        for database in catalog
            .databases
            .iter()
            .filter(|database| representable(&database.name))
        {
            let mut schemas = Vec::new();
            for schema in database
                .schemas
                .iter()
                .filter(|schema| representable(&schema.name))
            {
                let tables = unique_names(&schema.tables);
                let views = unique_names(&schema.views);
                if tables.is_empty() && views.is_empty() {
                    continue;
                }
                let position = |relation, view| Position {
                    database: snapshot.databases.len(),
                    schema: schemas.len(),
                    relation,
                    view,
                };
                order.extend((0..tables.len()).map(|i| position(i, false)));
                order.extend((0..views.len()).map(|i| position(i, true)));
                schemas.push(SchemaNode {
                    name: schema.name.clone(),
                    tables,
                    views,
                });
            }
            if !schemas.is_empty() {
                snapshot.databases.push(DatabaseNode {
                    name: database.name.clone(),
                    schemas,
                });
            }
        }
        // Stable original order when ASCII-folded keys compare equal. The
        // connection label/id were common to every old native result.
        order.sort_by(
            |&a, &b| match (a.relation(&snapshot), b.relation(&snapshot)) {
                (Some(x), Some(y)) => ascii_cmp(x.database, y.database)
                    .then_with(|| ascii_cmp(x.schema, y.schema))
                    .then_with(|| a.view.cmp(&b.view))
                    .then_with(|| ascii_cmp(x.name, y.name)),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
        );
        Self {
            snapshot,
            order,
            connection_name: profile.map(|profile| profile.name.clone()),
            engine: profile
                .map(|profile| profile.engine.clone())
                .unwrap_or_default(),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub(super) fn relation(&self, position: usize) -> Option<Relation<'_>> {
        self.order.get(position)?.relation(&self.snapshot)
    }

    pub(super) fn matches<'a>(
        &'a self,
        query: &'a str,
    ) -> impl Iterator<Item = (usize, Relation<'a>, Option<&'static str>)> + 'a {
        let query = query.trim();
        self.order
            .iter()
            .copied()
            .enumerate()
            .filter_map(move |(position, item)| {
                let relation = item.relation(&self.snapshot)?;
                if query.is_empty() {
                    return Some((position, relation, None));
                }
                // The Native producer never supplied host, column, or standalone
                // objects. Table and object were the same literal name and object
                // was first, so the old match reason is unchanged.
                let fields = [
                    ("name", self.connection_name.as_deref().unwrap_or("")),
                    ("database", relation.database),
                    ("type", self.engine.as_str()),
                    ("schema", relation.schema),
                    ("object", relation.name),
                ];
                let reason = fields.into_iter().find_map(|(reason, value)| {
                    value
                        .as_bytes()
                        .windows(query.len())
                        .any(|candidate| candidate.eq_ignore_ascii_case(query.as_bytes()))
                        .then_some(reason)
                })?;
                Some((position, relation, Some(reason)))
            })
            .take(MAX_RESULTS)
    }
}
