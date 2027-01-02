
use datazen_ui_api::{
    native_ai_profiles::NativeAiProfileEdit, AiMemoryCloudPolicy, AiMemorySettings, AiMemoryStatus,
    AiMemoryUpdateInput,
};
use rune::{El, FileDialogOptions, Tx};

use crate::views::settings::{
    memory_section::MemorySection,
    memory_section_state::{MemoryExportFormat, MEMORY_CLOUD_POLICIES, MEMORY_PAGE_LIMIT},
};
use crate::{i18n::t, AppState};

fn active(state: &AppState) -> bool {
    super::owns_model_settings(state) && state.desktop.supports_native_ai_memory_management()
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
    let params = state.ai.native_ai_profiles.memory.list_params();
    let page = state.desktop.read_native_ai_memories(&params);
    let stats = state.desktop.read_native_ai_memory_stats().ok();
    let org = state
        .desktop
        .read_native_ai_org_memories(MEMORY_PAGE_LIMIT, 0)
        .ok();
    let memory = &mut state.ai.native_ai_profiles.memory;
    memory.begin_load();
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
    let Some(settings) = state.ai.native_ai_profiles.settings.as_ref() else {
        return;
    };
    let expected_memory = settings.memory.clone();
    let ok = state.edit_native_ai_profiles(NativeAiProfileEdit::SaveMemory {
        expected_memory,
        memory: next.clone(),
    });
    state
        .ai.native_ai_profiles
        .memory
        .note_persist_result(&next, ok);
    if ok {
        reload(state);
    } else {
        state.ai.native_ai_profiles.memory.error = Some(t("common.error").to_owned());
    }
}

pub(super) fn view(state: &AppState, dark: bool, layer: &mut Vec<El>) -> El {
    let ui = &state.ai.native_ai_profiles;
    let connections = state
        .connection.desktop_connections
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|connection| (connection.id.clone(), connection.name.clone()))
        .collect::<Vec<_>>();
    MemorySection::new(
        &ui.memory,
        dark,
        &connections,
        |s: &mut AppState| &mut s.ai.native_ai_profiles.memory.search,
        |s: &mut AppState| {
            let ui = &mut s.ai.native_ai_profiles;
            if let Some(editing) = ui.memory.editing.as_mut() {
                &mut editing.subject
            } else {
                &mut ui.unmounted_memory_subject
            }
        },
        |s: &mut AppState| {
            let ui = &mut s.ai.native_ai_profiles;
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
        let memory = &mut s.ai.native_ai_profiles.memory;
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
        let next = s.ai.native_ai_profiles.memory.confirm_enable();
        save_settings(s, next);
    })
    .on_cancel_enable(|s| s.ai.native_ai_profiles.memory.cancel_enable())
    .on_set_auto_learn(|s, enabled| {
        if !active(s) {
            return;
        }
        let next = AiMemorySettings {
            auto_learn: enabled,
            ..s.ai.native_ai_profiles.memory.memory.clone()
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
        let next = s.ai.native_ai_profiles.memory.set_cloud_policy(policy);
        save_settings(s, next);
    })
    .on_search_commit(reload)
    .on_set_connection_filter(|s, value| {
        s.ai.native_ai_profiles.memory.connection_filter = value;
        reload(s);
    })
    .on_set_kind_filter(|s, value| {
        s.ai.native_ai_profiles.memory.kind_filter = value;
        reload(s);
    })
    .on_set_status_filter(|s, value| {
        s.ai.native_ai_profiles.memory.status_filter = value;
        reload(s);
    })
    .on_refresh(reload)
    .on_toggle_selected(|s, id| s.ai.native_ai_profiles.memory.toggle_selected(&id))
    .on_toggle_all(|s| s.ai.native_ai_profiles.memory.toggle_all())
    .on_update_row(|s, id| {
        if !active(s) {
            return;
        }
        let Some(editing) = s.ai.native_ai_profiles.memory.editing.as_ref() else {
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
                s.ai.native_ai_profiles.memory.cancel_edit();
                reload(s);
            }
            Err(error) => s.ai.native_ai_profiles.memory.error = Some(error),
        }
    })
    .on_confirm_all(|s| {
        if !active(s) {
            return;
        }
        let ids = s
            .ai.native_ai_profiles
            .memory
            .candidate_entries()
            .iter()
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>();
        for id in ids {
            if let Err(error) = s.desktop.confirm_native_ai_memory(&id) {
                s.ai.native_ai_profiles.memory.error = Some(error);
                return;
            }
        }
        s.ai.native_ai_profiles.memory.selected.clear();
        reload(s);
    })
    .on_delete_one(|s, id| delete(s, &[id]))
    .on_delete_selected(|s| {
        if !active(s) {
            return;
        }
        let ids = s
            .ai.native_ai_profiles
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
            Err(error) => s.ai.native_ai_profiles.memory.error = Some(error),
        }
    })
    .on_begin_edit(|s, id| s.ai.native_ai_profiles.memory.begin_edit(&id))
    .on_cancel_edit(|s| s.ai.native_ai_profiles.memory.cancel_edit())
    .on_export(export)
    .on_select_toggle(|s, which| s.ai.native_ai_profiles.memory.toggle_select(which))
    .on_select_close(|s| s.ai.native_ai_profiles.memory.close_select())
    .build(layer)
}

fn confirm(state: &mut AppState, id: &str) {
    if !active(state) {
        return;
    }
    match state.desktop.confirm_native_ai_memory(id) {
        Ok(_) => reload(state),
        Err(error) => state.ai.native_ai_profiles.memory.error = Some(error),
    }
}

fn reject(state: &mut AppState, id: &str) {
    if !active(state) {
        return;
    }
    match state.desktop.reject_native_ai_memory(id) {
        Ok(_) => reload(state),
        Err(error) => state.ai.native_ai_profiles.memory.error = Some(error),
    }
}

fn delete(state: &mut AppState, ids: &[String]) {
    if !active(state) || ids.is_empty() {
        return;
    }
    for id in ids {
        if let Err(error) = state.desktop.delete_native_ai_memory(id) {
            state.ai.native_ai_profiles.memory.error = Some(error);
            return;
        }
    }
    state.ai.native_ai_profiles.memory.note_deleted(ids);
    reload(state);
}

fn merge_selected(state: &mut AppState) {
    if !active(state) {
        return;
    }
    let Some((ids, patch)) = state.ai.native_ai_profiles.memory.merge_request() else {
        return;
    };
    if let Err(error) = state.desktop.update_native_ai_memory(&ids[0], patch) {
        state.ai.native_ai_profiles.memory.error = Some(error);
        return;
    }
    delete(state, &ids[1..]);
    state.ai.native_ai_profiles.memory.selected.clear();
    reload(state);
}

fn export(state: &mut AppState, tx: &mut Tx, format: MemoryExportFormat) {
    if !active(state) {
        return;
    }
    let status_filter = state.ai.native_ai_profiles.memory.selected_status();
    let contents = match state
        .desktop
        .export_native_ai_memories(format.as_str(), status_filter)
    {
        Ok(contents) => contents,
        Err(error) => {
            state.ai.native_ai_profiles.memory.error = Some(error);
            return;
        }
    };
    state.ai.native_ai_profiles.memory.note_export_ready();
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
                    Err(error) => s.ai.native_ai_profiles.memory.error = Some(error),
                },
                Ok(None) => {}
                Err(_) => {
                    s.ai.native_ai_profiles.memory.error = Some(t("common.exportFailed").to_owned());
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
        use datazen_ui_api::AiMemoryKind;
        let mut state = crate::views::settings::memory_section_state::MemorySectionState::default();
        state.status_filter = "active".into();
        state.kind_filter = "schema_note".into();
        assert_eq!(state.list_params().status, Some(AiMemoryStatus::Active));
        assert_eq!(state.list_params().kind, Some(AiMemoryKind::SchemaNote));
        state.status_filter = "unknown".into();
        state.kind_filter = "unknown".into();
        assert_eq!(state.list_params().status, None);
        assert_eq!(state.list_params().kind, None);
        assert_eq!(
            cloud_policy("disable_cloud"),
            Some(AiMemoryCloudPolicy::DisableCloud)
        );
        assert_eq!(cloud_policy("unknown"), None);
    }

    #[test]
    fn all_filter_options_round_trip_without_accepting_case_variants() {
        use crate::views::settings::memory_section_state::{MEMORY_KINDS, MEMORY_STATUSES};
        let mut state = crate::views::settings::memory_section_state::MemorySectionState::default();
        for option in MEMORY_STATUSES {
            state.status_filter = option.as_str().into();
            assert_eq!(state.list_params().status, Some(option));
        }
        for option in MEMORY_KINDS {
            state.kind_filter = option.as_str().into();
            assert_eq!(state.list_params().kind, Some(option));
        }
        for option in MEMORY_CLOUD_POLICIES {
            assert_eq!(cloud_policy(option.as_str()), Some(option));
        }
        state.status_filter = "ACTIVE".into();
        state.kind_filter = "Schema_Note".into();
        assert_eq!(state.list_params().status, None);
        assert_eq!(state.list_params().kind, None);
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
        assert!(state.merge_request().is_none());
        state.toggle_all();
        let (ids, patch) = state.merge_request().expect("at least two entries");
        assert_eq!(ids, ["z", "a", "b", "c"]);
        assert_eq!(patch.subject, None, "retain the first subject");
        assert_eq!(patch.content.as_deref(), Some("First\n\nNext"));
        assert_eq!(patch.confidence, Some(0.0));
        assert_eq!(patch.status, Some(AiMemoryStatus::Active));
    }
}
