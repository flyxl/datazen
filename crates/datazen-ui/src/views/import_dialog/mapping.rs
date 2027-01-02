
use super::{MappingConflict, MappingEntry, MappingMode, MappingPlan};

pub fn plan_import_mapping(
    source_columns: &[String],
    target_columns: &[String],
    mode: MappingMode,
    overrides: &[(String, Option<String>)],
) -> MappingPlan {
    let mut entries: Vec<MappingEntry> = Vec::new();
    let mut used_targets: Vec<String> = Vec::new();
    let mark_used = |target: &str, used: &mut Vec<String>| {
        if !used.iter().any(|name| name == target) {
            used.push(target.to_owned());
        }
    };

    for source in source_columns {
        let Some((_, target)) = overrides.iter().find(|(name, _)| name == source) else {
            continue;
        };
        let target = target.clone();
        if let Some(name) = target.as_deref() {
            mark_used(name, &mut used_targets);
        }
        entries.push(MappingEntry {
            source: source.clone(),
            target,
        });
    }

    if matches!(mode, MappingMode::Auto | MappingMode::Name) {
        for source in source_columns {
            if entries.iter().any(|entry| entry.source == *source) {
                continue;
            }
            let found = target_columns
                .iter()
                .find(|target| target.to_lowercase() == source.to_lowercase());
            if let Some(target) = found {
                mark_used(target, &mut used_targets);
                entries.push(MappingEntry {
                    source: source.clone(),
                    target: Some(target.clone()),
                });
            }
        }
    }

    if matches!(mode, MappingMode::Auto | MappingMode::Position) {
        let free: Vec<&String> = target_columns
            .iter()
            .filter(|target| !used_targets.iter().any(|name| name == *target))
            .collect();
        let mut free_index = 0usize;
        for source in source_columns {
            if entries.iter().any(|entry| entry.source == *source) {
                continue;
            }
            let target = free.get(free_index).copied();
            free_index += 1;
            if let Some(name) = target {
                mark_used(name, &mut used_targets);
            }
            entries.push(MappingEntry {
                source: source.clone(),
                target: target.cloned(),
            });
        }
    }

    for source in source_columns {
        if entries.iter().any(|entry| entry.source == *source) {
            continue;
        }
        entries.push(MappingEntry {
            source: source.clone(),
            target: None,
        });
    }

    let mut writers: Vec<(String, Vec<String>)> = Vec::new();
    for entry in &entries {
        let Some(target) = entry.target.as_deref() else {
            continue;
        };
        if let Some((_, sources)) = writers.iter_mut().find(|(name, _)| name == target) {
            sources.push(entry.source.clone());
        } else {
            writers.push((target.to_owned(), vec![entry.source.clone()]));
        }
    }
    let conflicts: Vec<MappingConflict> = writers
        .into_iter()
        .filter(|(_, sources)| sources.len() > 1)
        .map(|(target, sources)| MappingConflict { target, sources })
        .collect();

    let unmapped: Vec<String> = entries
        .iter()
        .filter(|entry| entry.target.is_none())
        .map(|entry| entry.source.clone())
        .collect();
    let untargeted: Vec<String> = target_columns
        .iter()
        .filter(|target| !used_targets.iter().any(|name| name == *target))
        .cloned()
        .collect();

    entries.sort_by_key(|entry| {
        source_columns
            .iter()
            .position(|source| source == &entry.source)
            .unwrap_or(usize::MAX)
    });

    MappingPlan {
        entries,
        conflicts,
        unmapped,
        untargeted,
    }
}

pub fn mapping_is_executable(plan: &MappingPlan) -> bool {
    plan.conflicts.is_empty() && plan.entries.iter().any(|entry| entry.target.is_some())
}
