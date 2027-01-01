//! Which tables are related to the ones already in play.
//!
//! Ported from React
//! `packages/frontend/src/lib/relationPrediction/relatedTables.ts`
//! (migration tasklist T121; this segment's tracker assigns the port as
//! T119 — the same tracker/tasklist renumbering the engine's header
//! records for T081/T082). The editor's completion list is built from the
//! schema tree, so it already contains every candidate table. What it
//! cannot know is which of them the user is *likely* to want next — and
//! that is exactly what a relationship tells us. Boosting beats filtering
//! here: a related table rises to the top, while an unrelated one stays
//! reachable, so the ranking never removes a valid choice.
//!
//! Only two evidence sources are used, because both are cheap:
//!
//! - **Declared foreign keys.** A loaded relation names its targets
//!   outright, so the target needs no extra fetch to be boosted.
//! - **Predicted relationships among the loaded relations.** These are
//!   the tables the statement already mentions, so no metadata beyond
//!   what is loaded is required.
//!
//! Prediction over the *whole* schema is deliberately not attempted: it
//! would need every table's primary key and column types, turning a
//! keystroke into a database-wide metadata fetch.
//!
//! ## Port decisions
//!
//! - `origin: 'declared' | 'predicted'` becomes the enum
//!   [`RelatedTableOrigin`] whose `as_str` pins the React literal, the
//!   family's standing rule for string-literal unions.
//! - `boost: number` is `i64`, not `f64`: the only values ever written are
//!   the two integer constants, and the field is only compared and summed
//!   with the completion's base boost — the crate's count precedent
//!   (chart_types' `distinctCount`), not the double a fractional JS number
//!   would need.
//! - React deduplicates through a `Map` keyed by table name and then
//!   sorts `seen.values()`. The comparator is total — boost descending,
//!   then name ascending, and names are unique map keys — so the result
//!   never depends on JS Map insertion order, and a [`HashMap`] plus the
//!   same comparator is exactly as deterministic here.
//! - `relatedTableBoostMap`'s `fold: (name: string) => string` parameter
//!   becomes a closure parameter (`F: Fn(&str) -> String`); React shares
//!   the hint objects into the output map, the port clones them (four
//!   small fields, and `RelatedTableHint` stays plain-owned).
//! - serde: nothing here is serialized (the completion list is a UI-side
//!   render concern), so these are plain structs — the same call
//!   `from_table_schema.rs` and `predict_relations/types.rs` made for the
//!   prediction family.

use std::collections::HashMap;

use super::from_table_schema::PredictionTable;
use super::predict_relations::{predict_relations, PredictionOptions};

/// A table worth surfacing, and why (React `RelatedTableHint`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedTableHint {
    /// Table name as it should be matched against a completion label.
    pub name: String,
    /// Declared constraints outrank inferences.
    pub origin: RelatedTableOrigin,
    /// Added to the completion's base boost; higher sorts first.
    pub boost: i64,
    /// The loaded table that leads here, for the completion's detail text.
    pub via: String,
}

/// React's `origin: 'declared' | 'predicted'` union.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelatedTableOrigin {
    Declared,
    Predicted,
}

impl RelatedTableOrigin {
    /// React's literal, pinned so the port stays auditable against the
    /// source.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Declared => "declared",
            Self::Predicted => "predicted",
        }
    }
}

/// A declared foreign key target is near-certain; an inference is a nudge.
pub const DECLARED_RELATION_BOOST: i64 = 20;
pub const PREDICTED_RELATION_BOOST: i64 = 12;

/// Keep the strongest reason for each table; a declared constraint already
/// covers anything a prediction could add. React's `push` closure, spelled
/// as a function so both loops share it.
fn push(seen: &mut HashMap<String, RelatedTableHint>, hint: RelatedTableHint) {
    if let Some(existing) = seen.get(&hint.name) {
        if existing.boost >= hint.boost {
            return;
        }
    }
    let key = hint.name.clone();
    seen.insert(key, hint);
}

/// Hints for tables related to `loaded`, most confident first.
///
/// `loaded` must be the relations the editor already has metadata for —
/// normally the tables referenced in the statement.
pub fn related_table_hints(loaded: &[PredictionTable]) -> Vec<RelatedTableHint> {
    if loaded.is_empty() {
        return Vec::new();
    }

    let mut seen: HashMap<String, RelatedTableHint> = HashMap::new();

    for table in loaded {
        for fk in &table.declared_foreign_keys {
            if fk.referenced_table == table.name {
                continue;
            }
            push(
                &mut seen,
                RelatedTableHint {
                    name: fk.referenced_table.clone(),
                    origin: RelatedTableOrigin::Declared,
                    boost: DECLARED_RELATION_BOOST,
                    via: table.name.clone(),
                },
            );
        }
    }

    for candidate in predict_relations(loaded, &PredictionOptions::default()) {
        let Some(from) = loaded.iter().find(|table| table.id == candidate.from_table) else {
            continue;
        };
        let Some(to) = loaded.iter().find(|table| table.id == candidate.to_table) else {
            continue;
        };
        // An ambiguous candidate is a poor hint; offering it would push a
        // coin flip to the top of the list.
        if candidate.ambiguous {
            continue;
        }
        push(
            &mut seen,
            RelatedTableHint {
                name: to.name.clone(),
                origin: RelatedTableOrigin::Predicted,
                boost: PREDICTED_RELATION_BOOST,
                via: from.name.clone(),
            },
        );
    }

    // React sorts `b.boost - a.boost || name asc`; the map's keys are unique
    // names, so the comparator is total and HashMap iteration order cannot
    // leak into the output.
    let mut hints: Vec<RelatedTableHint> = seen.into_values().collect();
    hints.sort_by(|a, b| b.boost.cmp(&a.boost).then_with(|| a.name.cmp(&b.name)));
    hints
}

/// Collapse hints into a boost lookup keyed by folded table name.
///
/// Folded so `Orders` and `orders` resolve to one entry: the completion
/// label is quoted per dialect, and the caller folds both sides the same
/// way.
pub fn related_table_boost_map<F>(
    hints: &[RelatedTableHint],
    fold: F,
) -> HashMap<String, RelatedTableHint>
where
    F: Fn(&str) -> String,
{
    let mut map: HashMap<String, RelatedTableHint> = HashMap::new();
    for hint in hints {
        let key = fold(&hint.name);
        let replace = match map.get(&key) {
            Some(existing) => existing.boost < hint.boost,
            None => true,
        };
        if replace {
            map.insert(key, hint.clone());
        }
    }
    map
}

#[cfg(test)]
mod tests;
