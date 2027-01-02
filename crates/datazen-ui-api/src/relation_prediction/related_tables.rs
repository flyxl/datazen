
use std::collections::HashMap;

use super::from_table_schema::PredictionTable;
use super::predict_relations::{predict_relations, PredictionOptions};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedTableHint {
    pub name: String,
    pub origin: RelatedTableOrigin,
    pub boost: i64,
    pub via: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelatedTableOrigin {
    Declared,
    Predicted,
}

impl RelatedTableOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Declared => "declared",
            Self::Predicted => "predicted",
        }
    }
}

pub const DECLARED_RELATION_BOOST: i64 = 20;
pub const PREDICTED_RELATION_BOOST: i64 = 12;

fn push(seen: &mut HashMap<String, RelatedTableHint>, hint: RelatedTableHint) {
    if let Some(existing) = seen.get(&hint.name) {
        if existing.boost >= hint.boost {
            return;
        }
    }
    let key = hint.name.clone();
    seen.insert(key, hint);
}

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

    let mut hints: Vec<RelatedTableHint> = seen.into_values().collect();
    hints.sort_by(|a, b| b.boost.cmp(&a.boost).then_with(|| a.name.cmp(&b.name)));
    hints
}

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
