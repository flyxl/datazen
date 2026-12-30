//! Native Settings → AI memory management over the host's encrypted store.

use datazen_ui_api::{
    native_ai_profiles::NativeAiProfileEdit, AiMemoryCloudPolicy, AiMemoryKind, AiMemoryListParams,
    AiMemorySettings, AiMemoryStatus, AiMemoryUpdateInput,
};
use rune::{El, FileDialogOptions, Tx};

use crate::views::settings::{
    memory_section::MemorySection,
    memory_section_state::{
        MemoryExportFormat, MEMORY_CLOUD_POLICIES, MEMORY_KINDS, MEMORY_PAGE_LIMIT, MEMORY_STATUSES,
    },
};
use crate::{i18n::t, AppState};

fn active(state: &AppState) -> bool {
    super::owns_model_settings(state) && state.desktop.supports_native_ai_memory_management()
}

fn status(value: &str) -> Option<AiMemoryStatus> {
    MEMORY_STATUSES
        .into_iter()
        .find(|status| status.as_str() == value)
}

fn kind(value: &str) -> Option<AiMemoryKind> {
    MEMORY_KINDS.into_iter().find(|kind| kind.as_str() == value)
}

fn cloud_policy(value: &str) -> Option<AiMemoryCloudPolicy> {
    MEMORY_CLOUD_POLICIES
        .into_iter()
        .find(|policy| policy.as_str() == value)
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
            limit: Some(MEMORY_PAGE_LIMIT),
            ..AiMemoryListParams::default()
        }
    };
    let page = state.desktop.read_native_ai_memories(&params);
    let stats = state.desktop.read_native_ai_memory_stats().ok();
    let org = state
        .desktop
        .read_native_ai_org_memories(MEMORY_PAGE_LIMIT, 0)
        .ok();
    let memory = &mut state.native_ai_profiles.memory;
    memory.begin_load();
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
    .on_merge_selected(merge_selected)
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
    let Some(merged) = state.native_ai_profiles.memory.merged_selection(0.0) else {
        return;
    };
    let ids = merged.ids;
    let patch = AiMemoryUpdateInput {
        content: Some(merged.content),
        confidence: Some(merged.confidence),
        status: Some(AiMemoryStatus::Active),
        ..AiMemoryUpdateInput::default()
    };
    if let Err(error) = state.desktop.update_native_ai_memory(&ids[0], patch) {
        state.native_ai_profiles.memory.error = Some(error);
        return;
    }
    delete(state, &ids[1..]);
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

    #[test]
    fn all_filter_options_round_trip_without_accepting_case_variants() {
        for option in MEMORY_STATUSES {
            assert_eq!(status(option.as_str()), Some(option));
        }
        for option in MEMORY_KINDS {
            assert_eq!(kind(option.as_str()), Some(option));
        }
        for option in MEMORY_CLOUD_POLICIES {
            assert_eq!(cloud_policy(option.as_str()), Some(option));
        }
        assert_eq!(status("ACTIVE"), None);
        assert_eq!(kind("Schema_Note"), None);
        assert_eq!(cloud_policy(" disable_cloud"), None);
    }

    #[test]
    fn merging_keeps_visible_order_skips_blank_or_duplicate_content_and_respects_the_floor() {
        let mut state = crate::views::settings::memory_section_state::MemorySectionState::default();
        let entry = |id: &str, content: &str, confidence: f64| {
            serde_json::from_value::<datazen_ui_api::AiMemoryEntry>(serde_json::json!({
                "id": id, "scopeType": "user", "scopeId": "owner", "kind": "preference",
                "subject": id, "content": content, "source": "explicit", "confidence": confidence,
                "sensitivity": "normal", "status": "candidate", "pinned": false, "useCount": 0,
                "createdAt": "", "updatedAt": ""
            }))
            .expect("valid memory row")
        };
        state.entries = vec![
            entry("z", " First ", -0.8),
            entry("a", "  ", -0.7),
            entry("b", "First", -0.6),
            entry("c", "Next", -0.9),
        ];
        state.toggle_selected("z");
        assert!(state.merged_selection(0.0).is_none());
        state.toggle_all();
        let merged = state.merged_selection(0.0).expect("at least two entries");
        assert_eq!(merged.subject, "z");
        assert_eq!(merged.ids, ["z", "a", "b", "c"]);
        assert_eq!(merged.content, "First\n\nNext");
        assert_eq!(merged.confidence, 0.0);
        assert_eq!(
            state.merged_selection(f64::MIN).map(|m| m.confidence),
            Some(-0.6)
        );
    }
}
