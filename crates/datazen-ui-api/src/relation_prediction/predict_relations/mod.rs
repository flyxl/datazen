
use std::collections::{HashMap, HashSet};

use super::from_table_schema::PredictionTable;
use super::normalize::{
    is_generic_key_name, normalize_data_type, normalize_identifier, singularize, type_family,
    TypeFamily,
};

#[cfg(test)]
mod tests;
mod types;

pub use types::{
    ColumnPair, PredictionEvidence, PredictionEvidenceCode, PredictionOptions, PredictionTier,
    RelationCandidate,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvidenceWeights {
    pub target_is_primary_key: f64,
    pub target_is_unique: f64,
    pub name_matches_table: f64,
    pub name_matches_table_stem: f64,
    pub name_matches_prefixed_table: f64,
    pub name_suffix_matches_table: f64,
    pub name_matches_key: f64,
    pub type_exact: f64,
    pub source_indexed: f64,
}

pub const EVIDENCE_WEIGHTS: EvidenceWeights = EvidenceWeights {
    target_is_primary_key: 0.4,
    target_is_unique: 0.3,
    name_matches_table: 0.4,
    name_matches_table_stem: 0.4,
    name_matches_prefixed_table: 0.25,
    name_suffix_matches_table: 0.15,
    name_matches_key: 0.3,
    type_exact: 0.1,
    source_indexed: 0.1,
};

pub const DEFAULT_HIGH_THRESHOLD: f64 = 0.8;
pub const DEFAULT_MEDIUM_THRESHOLD: f64 = 0.5;
pub const DEFAULT_AMBIGUITY_MARGIN: f64 = 0.15;


struct TargetKey {
    columns: Vec<String>,
    is_primary_key: bool,
}

#[derive(Clone)]
struct TargetColumnRef {
    table_pos: usize,
    table_name: String,
    key_index: usize,
    column_name: String,
    type_family: TypeFamily,
    normalized_data_type: String,
}

struct IndexEntry {
    target: TargetColumnRef,
    weight: f64,
    code: PredictionEvidenceCode,
}

struct PairMatch {
    source_pos: usize,
    source_column: String,
    target_pos: usize,
    target_key_columns: Vec<String>,
    target_column: String,
    score: f64,
    evidence: Vec<PredictionEvidence>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum GroupId {
    Composite {
        source_pos: usize,
        target_pos: usize,
        key_columns: Vec<String>,
    },
    Pair {
        source_pos: usize,
        target_pos: usize,
        source_column: String,
    },
}

fn evidence(code: PredictionEvidenceCode, weight: f64, detail: String) -> PredictionEvidence {
    PredictionEvidence {
        code,
        weight,
        detail,
    }
}

fn collect_target_keys(table: &PredictionTable) -> Vec<TargetKey> {
    let mut keys = Vec::new();
    if !table.primary_key.is_empty() {
        keys.push(TargetKey {
            columns: table.primary_key.clone(),
            is_primary_key: true,
        });
    }
    for set in &table.unique_column_sets {
        if set.is_empty() {
            continue;
        }
        let is_same_as_pk = set.len() == table.primary_key.len()
            && set.iter().all(|column| table.primary_key.contains(column));
        if is_same_as_pk {
            continue;
        }
        keys.push(TargetKey {
            columns: set.clone(),
            is_primary_key: false,
        });
    }
    keys
}

fn stem_suffixes(stem: &str) -> Vec<String> {
    let words: Vec<&str> = stem.split('_').collect();
    (1..words.len())
        .map(|start| words[start..].join("_"))
        .collect()
}

fn register_target_column(index: &mut HashMap<String, Vec<IndexEntry>>, target: &TargetColumnRef) {
    let table = normalize_identifier(&target.table_name);
    let stem = normalize_identifier(&singularize(&target.table_name));
    let key = normalize_identifier(&target.column_name);

    let mut add = |name: String, weight: f64, code: PredictionEvidenceCode| {
        if name.is_empty() {
            return;
        }
        index.entry(name).or_default().push(IndexEntry {
            target: target.clone(),
            weight,
            code,
        });
    };

    add(
        format!("{table}_{key}"),
        EVIDENCE_WEIGHTS.name_matches_table,
        PredictionEvidenceCode::NameMatchesTable,
    );
    if stem != table {
        add(
            format!("{stem}_{key}"),
            EVIDENCE_WEIGHTS.name_matches_table_stem,
            PredictionEvidenceCode::NameMatchesTableStem,
        );
    }
    if !is_generic_key_name(&target.column_name) {
        add(
            key.clone(),
            EVIDENCE_WEIGHTS.name_matches_key,
            PredictionEvidenceCode::NameMatchesKey,
        );
    }
    for suffix in stem_suffixes(&stem) {
        add(
            format!("{suffix}_{key}"),
            EVIDENCE_WEIGHTS.name_matches_prefixed_table,
            PredictionEvidenceCode::NameMatchesTableStem,
        );
    }
}

fn declared_foreign_key_columns(table: &PredictionTable) -> HashSet<String> {
    let mut covered = HashSet::new();
    for fk in &table.declared_foreign_keys {
        for column in &fk.columns {
            covered.insert(normalize_identifier(column));
        }
    }
    covered
}

fn candidate_id(from_table: &str, to_table: &str, pairs: &[ColumnPair]) -> String {
    let rendered = pairs
        .iter()
        .map(|pair| format!("{}={}", pair.left, pair.right))
        .collect::<Vec<_>>()
        .join(",");
    format!("predicted-{from_table}-{to_table}-{rendered}")
}

pub fn predict_relations(
    tables: &[PredictionTable],
    options: &PredictionOptions,
) -> Vec<RelationCandidate> {
    if tables.len() < 2 {
        return Vec::new();
    }

    let high_threshold = options.high_threshold.unwrap_or(DEFAULT_HIGH_THRESHOLD);
    let medium_threshold = options.medium_threshold.unwrap_or(DEFAULT_MEDIUM_THRESHOLD);
    let ambiguity_margin = options.ambiguity_margin.unwrap_or(DEFAULT_AMBIGUITY_MARGIN);
    let allow_cross_schema = options.allow_cross_schema.unwrap_or(false);

    let keys_by_table: Vec<Vec<TargetKey>> = tables.iter().map(collect_target_keys).collect();

    let mut index: HashMap<String, Vec<IndexEntry>> = HashMap::new();
    for (table_pos, table) in tables.iter().enumerate() {
        for (key_index, target_key) in keys_by_table[table_pos].iter().enumerate() {
            for key_column in &target_key.columns {
                let normalized_key_column = normalize_identifier(key_column);
                let Some(column) = table.columns.iter().find(|candidate| {
                    normalize_identifier(&candidate.name) == normalized_key_column
                }) else {
                    continue;
                };
                register_target_column(
                    &mut index,
                    &TargetColumnRef {
                        table_pos,
                        table_name: table.name.clone(),
                        key_index,
                        column_name: key_column.clone(),
                        type_family: type_family(&column.data_type),
                        normalized_data_type: normalize_data_type(&column.data_type),
                    },
                );
            }
        }
    }

    let mut matches: Vec<PairMatch> = Vec::new();

    for (source_pos, source) in tables.iter().enumerate() {
        let covered = declared_foreign_key_columns(source);

        for column in &source.columns {
            if covered.contains(&normalize_identifier(&column.name)) {
                continue;
            }

            let source_name = normalize_identifier(&column.name);
            if source_name.is_empty() {
                continue;
            }

            let mut entries: Option<&[IndexEntry]> = index
                .get(&source_name)
                .map(Vec::as_slice)
                .filter(|bucket| !bucket.is_empty());
            let mut weight_override: Option<f64> = None;
            if entries.is_none() {
                for suffix in stem_suffixes(&source_name) {
                    if let Some(found) = index
                        .get(&suffix)
                        .map(Vec::as_slice)
                        .filter(|bucket| !bucket.is_empty())
                    {
                        entries = Some(found);
                        weight_override = Some(EVIDENCE_WEIGHTS.name_suffix_matches_table);
                        break;
                    }
                }
            }
            let Some(entries) = entries else {
                continue;
            };

            let source_family = type_family(&column.data_type);
            let source_normalized_type = normalize_data_type(&column.data_type);
            let mut best_per_key: Vec<((usize, usize, String), usize, f64)> = Vec::new();
            for (entry_pos, entry) in entries.iter().enumerate() {
                let target = &entry.target;
                if target.table_pos == source_pos {
                    continue;
                }
                if !allow_cross_schema && tables[target.table_pos].schema != source.schema {
                    continue;
                }
                if target.type_family != source_family {
                    continue;
                }

                let weight = match weight_override {
                    None => entry.weight,
                    Some(override_weight) => entry.weight.min(override_weight),
                };
                let dedupe_key = (
                    target.table_pos,
                    target.key_index,
                    normalize_identifier(&target.column_name),
                );
                let existing = best_per_key
                    .iter()
                    .position(|(existing, _, _)| *existing == dedupe_key);
                if let Some(position) = existing {
                    if weight > best_per_key[position].2 {
                        best_per_key[position] = (dedupe_key, entry_pos, weight);
                    }
                } else {
                    best_per_key.push((dedupe_key, entry_pos, weight));
                }
            }

            for (_, entry_pos, weight) in &best_per_key {
                let entry = &entries[*entry_pos];
                let target = &entry.target;
                let Some(target_key) = keys_by_table[target.table_pos].get(target.key_index) else {
                    continue;
                };

                let mut found: Vec<PredictionEvidence> = vec![
                    evidence(
                        entry.code,
                        *weight,
                        match entry.code {
                            PredictionEvidenceCode::NameMatchesKey => format!(
                                "{} shares the key name {}",
                                column.name, target.column_name
                            ),
                            PredictionEvidenceCode::NameMatchesTable => format!(
                                "{} names {}.{}",
                                column.name, target.table_name, target.column_name
                            ),
                            _ => format!(
                                "{} names the distinguishing word of {}.{}",
                                column.name, target.table_name, target.column_name
                            ),
                        },
                    ),
                    evidence(
                        if target_key.is_primary_key {
                            PredictionEvidenceCode::TargetIsPrimaryKey
                        } else {
                            PredictionEvidenceCode::TargetIsUnique
                        },
                        if target_key.is_primary_key {
                            EVIDENCE_WEIGHTS.target_is_primary_key
                        } else {
                            EVIDENCE_WEIGHTS.target_is_unique
                        },
                        format!(
                            "{}.{} is {}",
                            target.table_name,
                            target.column_name,
                            if target_key.is_primary_key {
                                "the primary key"
                            } else {
                                "unique"
                            }
                        ),
                    ),
                ];

                if source_normalized_type == target.normalized_data_type {
                    found.push(evidence(
                        PredictionEvidenceCode::TypeExact,
                        EVIDENCE_WEIGHTS.type_exact,
                        format!("type {}", column.data_type),
                    ));
                } else {
                    found.push(evidence(
                        PredictionEvidenceCode::TypeCompatible,
                        0.0,
                        format!("{} is compatible with the target key", column.data_type),
                    ));
                }

                if column.indexed {
                    found.push(evidence(
                        PredictionEvidenceCode::SourceIndexed,
                        EVIDENCE_WEIGHTS.source_indexed,
                        "column is indexed".to_string(),
                    ));
                }

                let score: f64 = found.iter().map(|item| item.weight).sum();
                matches.push(PairMatch {
                    source_pos,
                    source_column: column.name.clone(),
                    target_pos: target.table_pos,
                    target_key_columns: target_key.columns.clone(),
                    target_column: target.column_name.clone(),
                    score,
                    evidence: found,
                });
            }
        }
    }

    let mut by_source_column: HashMap<(usize, String), Vec<&PairMatch>> = HashMap::new();
    for matched in &matches {
        by_source_column
            .entry((
                matched.source_pos,
                normalize_identifier(&matched.source_column),
            ))
            .or_default()
            .push(matched);
    }

    let mut ambiguous_columns: HashSet<(usize, String)> = HashSet::new();
    for (key, bucket) in &by_source_column {
        if bucket.len() < 2 {
            continue;
        }
        let mut sorted: Vec<&PairMatch> = bucket.clone();
        sorted.sort_by(|a, b| b.score.total_cmp(&a.score));
        if let (Some(top), Some(runner_up)) = (sorted.first(), sorted.get(1)) {
            if tables[top.target_pos].id != tables[runner_up.target_pos].id
                && top.score - runner_up.score <= ambiguity_margin
            {
                ambiguous_columns.insert(key.clone());
            }
        }
    }

    let mut grouped: HashMap<GroupId, Vec<&PairMatch>> = HashMap::new();
    let mut group_order: Vec<GroupId> = Vec::new();
    for matched in &matches {
        let group_id = if matched.target_key_columns.len() > 1 {
            GroupId::Composite {
                source_pos: matched.source_pos,
                target_pos: matched.target_pos,
                key_columns: matched.target_key_columns.clone(),
            }
        } else {
            GroupId::Pair {
                source_pos: matched.source_pos,
                target_pos: matched.target_pos,
                source_column: normalize_identifier(&matched.source_column),
            }
        };
        let is_new = !grouped.contains_key(&group_id);
        if is_new {
            group_order.push(group_id.clone());
        }
        grouped.entry(group_id).or_default().push(matched);
    }

    let mut candidates: Vec<RelationCandidate> = Vec::new();
    for group_id in &group_order {
        let Some(group) = grouped.get(group_id) else {
            continue;
        };

        if let GroupId::Composite { key_columns, .. } = group_id {
            let matched: HashSet<String> = group
                .iter()
                .map(|matched| normalize_identifier(&matched.target_column))
                .collect();
            let complete = key_columns
                .iter()
                .all(|column| matched.contains(&normalize_identifier(column)));
            if !complete {
                continue;
            }
        }

        let Some(mut best) = group.first().copied() else {
            continue;
        };
        for matched in group.iter().copied().skip(1) {
            if matched.score > best.score {
                best = matched;
            }
        }

        let mut pairs: Vec<ColumnPair> = group
            .iter()
            .map(|matched| ColumnPair {
                left: matched.source_column.clone(),
                right: matched.target_column.clone(),
            })
            .collect();
        pairs.sort_by(|a, b| a.left.cmp(&b.left));

        if best.score < medium_threshold {
            continue;
        }

        let ambiguous = group.iter().any(|matched| {
            ambiguous_columns.contains(&(
                matched.source_pos,
                normalize_identifier(&matched.source_column),
            ))
        });

        let mut evidence_list = best.evidence.clone();
        if ambiguous {
            evidence_list.push(evidence(
                PredictionEvidenceCode::Ambiguous,
                0.0,
                "more than one table matches this column equally well".to_string(),
            ));
        }

        candidates.push(RelationCandidate {
            id: candidate_id(
                &tables[best.source_pos].id,
                &tables[best.target_pos].id,
                &pairs,
            ),
            from_table: tables[best.source_pos].id.clone(),
            to_table: tables[best.target_pos].id.clone(),
            column_pairs: pairs,
            score: (best.score * 1000.0).round() / 1000.0,
            tier: if !ambiguous && best.score >= high_threshold {
                PredictionTier::High
            } else {
                PredictionTier::Medium
            },
            evidence: evidence_list,
            ambiguous,
        });
    }

    candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
    candidates
}
