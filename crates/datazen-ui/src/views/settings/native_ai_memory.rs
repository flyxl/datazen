//! Native Settings → AI memory management over the host's encrypted store.

use datazen_ui_api::{
    native_ai_profiles::NativeAiProfileEdit, AiMemoryCloudPolicy, AiMemoryKind, AiMemoryListParams,
    AiMemorySettings, AiMemoryStatus, AiMemoryUpdateInput,
};
use rune::{El, FileDialogOptions, Tx};

use crate::views::settings::{
    memory_section::MemorySection,
    memory_section_state::{MemoryExportFormat, MemorySelect},
};
use crate::{i18n::t, AppState};

fn active(state: &AppState) -> bool {
    super::owns_model_settings(state) && state.desktop.supports_native_ai_memory_management()
}

fn status(value: &str) -> Option<AiMemoryStatus> {
    match value {
        "candidate" => Some(AiMemoryStatus::Candidate),
        "active" => Some(AiMemoryStatus::Active),
        "rejected" => Some(AiMemoryStatus::Rejected),
        "archived" => Some(AiMemoryStatus::Archived),
        "stale" => Some(AiMemoryStatus::Stale),
        _ => None,
    }
}

fn kind(value: &str) -> Option<AiMemoryKind> {
    match value {
        "preference" => Some(AiMemoryKind::Preference),
        "glossary" => Some(AiMemoryKind::Glossary),
        "relationship" => Some(AiMemoryKind::Relationship),
        "pattern" => Some(AiMemoryKind::Pattern),
        "correction" => Some(AiMemoryKind::Correction),
        "environment" => Some(AiMemoryKind::Environment),
        "negative" => Some(AiMemoryKind::Negative),
        "schema_note" => Some(AiMemoryKind::SchemaNote),
        _ => None,
    }
}

fn cloud_policy(value: &str) -> Option<AiMemoryCloudPolicy> {
    match value {
        "normal_only" => Some(AiMemoryCloudPolicy::NormalOnly),
        "allow_internal" => Some(AiMemoryCloudPolicy::AllowInternal),
        "disable_cloud" => Some(AiMemoryCloudPolicy::DisableCloud),
        _ => None,
    }
}

fn reload(state: &mut AppState) {
    if !active(state) {
        return;
    }
    let params = {
        let memory = &state.native_ai_profiles.memory;
        let search = memory.search.text.trim();
        AiMemoryListParams {
            status: status(&memory.status_filter),
            kind: kind(&memory.kind_filter),
            connection_id: (!memory.connection_filter.is_empty())
                .then(|| memory.connection_filter.clone()),
            query: (!search.is_empty()).then(|| search.to_owned()),
            limit: Some(200),
            ..AiMemoryListParams::default()
        }
    };
    let page = state.desktop.read_native_ai_memories(&params);
    let stats = state.desktop.read_native_ai_memory_stats().ok();
    let org = state.desktop.read_native_ai_org_memories(200, 0).ok();
    let memory = &mut state.native_ai_profiles.memory;
    memory.loading = true;
    memory.error = None;
    memory.load_deadline = None;
    match page {
        Ok(page) => memory.apply_loaded(page.entries, params.query.is_some()),
        Err(error) => memory.deliver_load_error(error),
    }
    memory.deliver_stats(stats);
    memory.deliver_org(org.map_or_else(Vec::new, |page| page.entries));
    memory.load_finished();
}

pub(super) fn refresh(state: &mut AppState) -> bool {
    if !active(state) {
        return false;
    }
    reload(state);
    true
}

fn save_settings(state: &mut AppState, next: AiMemorySettings) {
    if !active(state) {
        return;
    }
    let Some(settings) = state.native_ai_profiles.settings.as_ref() else {
        return;
    };
    let expected_memory = settings.memory.clone();
    let ok = state.edit_native_ai_profiles(NativeAiProfileEdit::SaveMemory {
        expected_memory,
        memory: next.clone(),
    });
    state
        .native_ai_profiles
        .memory
        .note_persist_result(&next, ok);
    if ok {
        reload(state);
    } else {
        state.native_ai_profiles.memory.error = Some(t("common.error").to_owned());
    }
}

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let ui = &state.native_ai_profiles;
    let connections = state
        .desktop_connections
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|connection| (connection.id.clone(), connection.name.clone()))
        .collect::<Vec<_>>();
    MemorySection::new(
        &ui.memory,
        dark,
        0.0,
        &connections,
        |s: &mut AppState| &mut s.native_ai_profiles.memory.search,
        |s: &mut AppState| {
            let ui = &mut s.native_ai_profiles;
            if let Some(editing) = ui.memory.editing.as_mut() {
                &mut editing.subject
            } else {
                &mut ui.unmounted_memory_subject
            }
        },
        |s: &mut AppState| {
            let ui = &mut s.native_ai_profiles;
            if let Some(editing) = ui.memory.editing.as_mut() {
                &mut editing.content
            } else {
                &mut ui.unmounted_memory_content
            }
        },
    )
    .on_toggle_enabled(|s, enabled| {
        if !active(s) {
            return;
        }
        let memory = &mut s.native_ai_profiles.memory;
        if !memory.toggle_enabled(enabled) {
            return;
        }
        let next = AiMemorySettings {
            enabled,
            ..memory.memory.clone()
        };
        save_settings(s, next);
    })
    .on_confirm_enable(|s| {
        if !active(s) {
            return;
        }
        let next = s.native_ai_profiles.memory.confirm_enable();
        save_settings(s, next);
    })
    .on_cancel_enable(|s| s.native_ai_profiles.memory.cancel_enable())
    .on_set_auto_learn(|s, enabled| {
        if !active(s) {
            return;
        }
        let next = AiMemorySettings {
            auto_learn: enabled,
            ..s.native_ai_profiles.memory.memory.clone()
        };
        save_settings(s, next);
    })
    .on_set_cloud_policy(|s, value| {
        if !active(s) {
            return;
        }
        let Some(policy) = cloud_policy(value) else {
            return;
        };
        let next = s.native_ai_profiles.memory.set_cloud_policy(policy);
        save_settings(s, next);
    })
    .on_search_commit(reload)
    .on_set_connection_filter(|s, value| {
        s.native_ai_profiles.memory.connection_filter = value;
        reload(s);
    })
    .on_set_kind_filter(|s, value| {
        s.native_ai_profiles.memory.kind_filter = value;
        reload(s);
    })
    .on_set_status_filter(|s, value| {
        s.native_ai_profiles.memory.status_filter = value;
        reload(s);
    })
    .on_refresh(reload)
    .on_toggle_selected(|s, id| s.native_ai_profiles.memory.toggle_selected(&id))
    .on_toggle_all(|s| s.native_ai_profiles.memory.toggle_all())
    .on_update_row(|s, id| {
        if !active(s) {
            return;
        }
        let Some(editing) = s.native_ai_profiles.memory.editing.as_ref() else {
            return;
        };
        if editing.id != id {
            return;
        }
        let patch = AiMemoryUpdateInput {
            subject: Some(editing.subject.text.clone()),
            content: Some(editing.content.text.clone()),
            ..AiMemoryUpdateInput::default()
        };
        match s.desktop.update_native_ai_memory(&id, patch) {
            Ok(_) => {
                s.native_ai_profiles.memory.cancel_edit();
                reload(s);
            }
            Err(error) => s.native_ai_profiles.memory.error = Some(error),
        }
    })
    .on_confirm_all(|s| {
        if !active(s) {
            return;
        }
        let ids = s
            .native_ai_profiles
            .memory
            .candidate_entries()
            .iter()
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>();
        for id in ids {
            if let Err(error) = s.desktop.confirm_native_ai_memory(&id) {
                s.native_ai_profiles.memory.error = Some(error);
                return;
            }
        }
        s.native_ai_profiles.memory.selected.clear();
        reload(s);
    })
    .on_delete_one(|s, id| delete(s, &[id]))
    .on_delete_selected(|s| {
        if !active(s) {
            return;
        }
        let ids = s
            .native_ai_profiles
            .memory
            .selected
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        delete(s, &ids);
    })
    .on_merge_selected(|s| merge_selected(s))
    .on_confirm_entry(|s, id| confirm(s, &id))
    .on_reject_entry(|s, id| reject(s, &id))
    .on_mark_reviewed(|s, id| {
        if !active(s) {
            return;
        }
        let patch = AiMemoryUpdateInput {
            status: Some(AiMemoryStatus::Active),
            ..AiMemoryUpdateInput::default()
        };
        match s.desktop.update_native_ai_memory(&id, patch) {
            Ok(_) => reload(s),
            Err(error) => s.native_ai_profiles.memory.error = Some(error),
        }
    })
    .on_begin_edit(|s, id| {
        if let Some(entry) = s
            .native_ai_profiles
            .memory
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
        {
            s.native_ai_profiles.memory.begin_edit(&entry);
        }
    })
    .on_cancel_edit(|s| s.native_ai_profiles.memory.cancel_edit())
    .on_export(export)
    .on_select_toggle(|s, which| s.native_ai_profiles.memory.toggle_select(which))
    .on_select_close(|s| s.native_ai_profiles.memory.close_select())
    .build(layer)
}

fn confirm(state: &mut AppState, id: &str) {
    if !active(state) {
        return;
    }
    match state.desktop.confirm_native_ai_memory(id) {
        Ok(_) => reload(state),
        Err(error) => state.native_ai_profiles.memory.error = Some(error),
    }
}

fn reject(state: &mut AppState, id: &str) {
    if !active(state) {
        return;
    }
    match state.desktop.reject_native_ai_memory(id) {
        Ok(_) => reload(state),
        Err(error) => state.native_ai_profiles.memory.error = Some(error),
    }
}

fn delete(state: &mut AppState, ids: &[String]) {
    if !active(state) || ids.is_empty() {
        return;
    }
    for id in ids {
        if let Err(error) = state.desktop.delete_native_ai_memory(id) {
            state.native_ai_profiles.memory.error = Some(error);
            return;
        }
    }
    state.native_ai_profiles.memory.note_deleted(ids, 0.0);
    reload(state);
}

fn merge_selected(state: &mut AppState) {
    if !active(state) {
        return;
    }
    let chosen = state
        .native_ai_profiles
        .memory
        .selected_candidates()
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    if chosen.len() < 2 {
        return;
    }
    let mut contents = Vec::<String>::new();
    for entry in &chosen {
        let content = entry.content.trim();
        if !content.is_empty() && !contents.iter().any(|existing| existing == content) {
            contents.push(content.to_owned());
        }
    }
    let patch = AiMemoryUpdateInput {
        content: Some(contents.join("\n\n")),
        confidence: Some(
            chosen
                .iter()
                .map(|entry| entry.confidence)
                .fold(0.0, f64::max),
        ),
        status: Some(AiMemoryStatus::Active),
        ..AiMemoryUpdateInput::default()
    };
    if let Err(error) = state.desktop.update_native_ai_memory(&chosen[0].id, patch) {
        state.native_ai_profiles.memory.error = Some(error);
        return;
    }
    delete(
        state,
        &chosen[1..]
            .iter()
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>(),
    );
    state.native_ai_profiles.memory.selected.clear();
    reload(state);
}

fn export(state: &mut AppState, tx: &mut Tx, format: MemoryExportFormat) {
    if !active(state) {
        return;
    }
    let status_filter = status(&state.native_ai_profiles.memory.status_filter);
    let contents = match state
        .desktop
        .export_native_ai_memories(format.as_str(), status_filter)
    {
        Ok(contents) => contents,
        Err(error) => {
            state.native_ai_profiles.memory.error = Some(error);
            return;
        }
    };
    state.native_ai_profiles.memory.notice = Some("settings.ai.memory.exportNotice".to_owned());
    tx.save_file(
        FileDialogOptions {
            title: t("settings.ai.memory.exportWarning").to_owned(),
            file_name: Some(format!("datazen-memory.{}", format.extension())),
            ..Default::default()
        }
        .filter("AI memory", &[format.extension()]),
        move |s: &mut AppState, result, _| {
            if !active(s) {
                return;
            }
            match result {
                Ok(Some(path)) => match s.desktop.save_native_ai_memory_export(path, contents) {
                    Ok(()) => {}
                    Err(error) => s.native_ai_profiles.memory.error = Some(error),
                },
                Ok(None) => {}
                Err(_) => {
                    s.native_ai_profiles.memory.error = Some(t("common.exportFailed").to_owned());
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_memory_filter_values_are_parsed_without_fallbacks() {
        assert_eq!(status("active"), Some(AiMemoryStatus::Active));
        assert_eq!(status("unknown"), None);
        assert_eq!(kind("schema_note"), Some(AiMemoryKind::SchemaNote));
        assert_eq!(kind("unknown"), None);
        assert_eq!(
            cloud_policy("disable_cloud"),
            Some(AiMemoryCloudPolicy::DisableCloud)
        );
        assert_eq!(cloud_policy("unknown"), None);
    }
}
