//! Credential-free review protocol for a saved object's Navigator projection.
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{ObjectFilterPrefs, native_sql_close::Owner as LiveOwner};

static GENERATION: AtomicU64 = AtomicU64::new(0);
pub const MAX_PATTERN_BYTES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner {
    window: u64,
    generation: u64,
}

impl Owner {
    pub fn next(window: u64) -> Option<Self> {
        let previous = GENERATION.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1)).ok()?;
        Some(Self { window, generation: previous + 1 })
    }

    pub fn generation(self) -> u64 { self.generation }

    pub fn supersedes(self, previous: Self) -> bool {
        self.window == previous.window && self.generation > previous.generation
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct BoundedPrefs(ObjectFilterPrefs);

impl BoundedPrefs {
    pub fn new(prefs: ObjectFilterPrefs) -> Option<Self> {
        if [&prefs.table_name_include, &prefs.table_name_exclude]
            .into_iter().flatten().any(|pattern| pattern.len() > MAX_PATTERN_BYTES)
        {
            return None;
        }
        let trim = |value: Option<String>| value.and_then(|value| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        });
        Some(Self(ObjectFilterPrefs {
            hide_system_schemas: prefs.hide_system_schemas.filter(|value| *value),
            table_name_include: trim(prefs.table_name_include),
            table_name_exclude: trim(prefs.table_name_exclude),
        }))
    }

    pub fn prefs(&self) -> &ObjectFilterPrefs { &self.0 }
}

#[derive(Clone)]
pub struct Attachment {
    pub live: LiveOwner,
    pub prefs: BoundedPrefs,
}

pub enum Request {
    Load { owner: Owner, live: LiveOwner },
    Save { owner: Owner, live: LiveOwner, prefs: BoundedPrefs },
    Cancel { owner: Owner, live: LiveOwner },
}

impl Request {
    pub fn scope(&self) -> (Owner, &LiveOwner) {
        match self {
            Self::Load { owner, live } | Self::Save { owner, live, .. } |
            Self::Cancel { owner, live } => (*owner, live),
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
    pub live: LiveOwner,
    pub outcome: Outcome,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_prefs_cap_utf8_bytes_before_normalizing_draft() {
        let include = |pattern| ObjectFilterPrefs {
            table_name_include: Some(pattern), ..Default::default()
        };
        assert!(BoundedPrefs::new(include("é".repeat(MAX_PATTERN_BYTES / 2))).is_some());
        assert!(BoundedPrefs::new(include("é".repeat(MAX_PATTERN_BYTES / 2 + 1))).is_none());
        assert!(BoundedPrefs::new(include(" ".repeat(MAX_PATTERN_BYTES + 1))).is_none());
        let normalized = BoundedPrefs::new(include("  app_*  ".into())).unwrap();
        assert_eq!(normalized.prefs().table_name_include.as_deref(), Some("app_*"));
    }
}
