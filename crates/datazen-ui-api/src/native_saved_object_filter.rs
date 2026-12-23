//! Credential-free review protocol for a saved object's Navigator projection.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

use crate::ObjectFilterPrefs;

static GENERATION: AtomicU64 = AtomicU64::new(0);
pub const MAX_PATTERN_BYTES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    window: u64,
    generation: u64,
}

impl Owner {
    pub fn next(window: u64) -> Option<Self> {
        let previous = GENERATION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .ok()?;
        Some(Self {
            window,
            generation: previous + 1,
        })
    }

    pub fn generation(self) -> u64 {
        self.generation
    }

    pub fn supersedes(self, previous: Self) -> bool {
        self.window == previous.window && self.generation > previous.generation
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct BoundedPrefs(ObjectFilterPrefs);

impl BoundedPrefs {
    pub fn new(prefs: ObjectFilterPrefs) -> Option<Self> {
        if [&prefs.table_name_include, &prefs.table_name_exclude]
            .into_iter()
            .flatten()
            .any(|pattern| pattern.len() > MAX_PATTERN_BYTES)
        {
            return None;
        }
        let trim = |value: Option<String>| {
            value.and_then(|value| {
                let value = value.trim();
                (!value.is_empty()).then(|| value.to_owned())
            })
        };
        Some(Self(ObjectFilterPrefs {
            hide_system_schemas: prefs.hide_system_schemas.filter(|value| *value),
            table_name_include: trim(prefs.table_name_include),
            table_name_exclude: trim(prefs.table_name_exclude),
        }))
    }

    pub fn prefs(&self) -> &ObjectFilterPrefs {
        &self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    pub connection_id: String,
    pub generation: u32,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    pub id: String,
    pub name: String,
    pub session: Option<Session>,
}

pub type SystemTables = BTreeMap<String, BTreeMap<String, BTreeSet<String>>>;

#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    pub session: Session,
    pub prefs: BoundedPrefs,
    pub system_tables: Arc<SystemTables>,
}

impl Attachment {
    pub fn shows_relation(&self, database: &str, schema: &str, name: &str) -> bool {
        let prefs = self.prefs.prefs();
        crate::should_show_database(database, prefs)
            && crate::should_show_schema(schema, prefs)
            && crate::matches_table_name_filter(name, prefs)
            && !(prefs.hide_system_schemas == Some(true)
                && self
                    .system_tables
                    .get(database)
                    .and_then(|schemas| schemas.get(schema))
                    .is_some_and(|names| names.contains(name)))
    }
}

pub enum Request {
    Load {
        owner: Owner,
        target: Target,
    },
    Save {
        owner: Owner,
        target: Target,
        prefs: BoundedPrefs,
    },
    Cancel {
        owner: Owner,
        target: Target,
    },
}

impl Request {
    pub fn scope(&self) -> (Owner, &Target) {
        match self {
            Self::Load { owner, target }
            | Self::Save { owner, target, .. }
            | Self::Cancel { owner, target } => (*owner, target),
        }
    }
}

pub enum Outcome {
    Loaded(BoundedPrefs),
    Saved(BoundedPrefs),
    Cancelled,
    Stale,
    Busy,
    Unavailable,
    Failed,
}

pub struct Delivery {
    pub owner: Owner,
    pub target: Target,
    pub outcome: Outcome,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_prefs_cap_utf8_bytes_before_normalizing_draft() {
        let include = |pattern| ObjectFilterPrefs {
            table_name_include: Some(pattern),
            ..Default::default()
        };
        assert!(BoundedPrefs::new(include("é".repeat(MAX_PATTERN_BYTES / 2))).is_some());
        assert!(BoundedPrefs::new(include("é".repeat(MAX_PATTERN_BYTES / 2 + 1))).is_none());
        assert!(BoundedPrefs::new(include(" ".repeat(MAX_PATTERN_BYTES + 1))).is_none());
        let normalized = BoundedPrefs::new(include("  app_*  ".into())).unwrap();
        assert_eq!(
            normalized.prefs().table_name_include.as_deref(),
            Some("app_*")
        );
    }

    #[test]
    fn system_table_metadata_applies_to_the_exact_database_and_schema() {
        let attachment = Attachment {
            session: Session {
                connection_id: "profile".into(),
                generation: 1,
            },
            prefs: BoundedPrefs::new(ObjectFilterPrefs {
                hide_system_schemas: Some(true),
                table_name_include: Some("shared".into()),
                ..ObjectFilterPrefs::default()
            })
            .unwrap(),
            system_tables: Arc::new(BTreeMap::from([(
                "app".into(),
                BTreeMap::from([("catalog".into(), BTreeSet::from(["shared".into()]))]),
            )])),
        };
        assert!(!attachment.shows_relation("app", "catalog", "shared"));
        assert!(attachment.shows_relation("app", "public", "shared"));
        assert!(attachment.shows_relation("second", "catalog", "shared"));
        assert!(!attachment.shows_relation("app", "information_schema", "shared"));
        assert!(!attachment.shows_relation("postgres", "public", "shared"));
        assert!(!attachment.shows_relation("app", "public", "other"));
    }
}
