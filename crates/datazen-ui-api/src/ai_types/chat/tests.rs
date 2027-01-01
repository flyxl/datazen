use super::*;

fn decode<T: serde::de::DeserializeOwned>(wire: serde_json::Value) -> T {
    serde_json::from_value(wire).unwrap_or_else(|error| panic!("wire decode failed: {error}"))
}

#[test]
fn message_statuses_keep_the_react_literals() {
    let table = [
        (AiMessageStatus::Complete, "complete"),
        (AiMessageStatus::Cancelled, "cancelled"),
        (AiMessageStatus::Failed, "failed"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMessageStatus = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
}

#[test]
fn message_roles_keep_the_react_literals() {
    let table = [
        (AiMessageRole::System, "system"),
        (AiMessageRole::User, "user"),
        (AiMessageRole::Assistant, "assistant"),
        (AiMessageRole::Tool, "tool"),
    ];
    for (value, literal) in table {
        assert_eq!(value.as_str(), literal);
        let parsed: AiMessageRole = decode(serde_json::json!(literal));
        assert_eq!(parsed, value);
        assert_eq!(
            serde_json::to_value(parsed).ok(),
            Some(serde_json::json!(literal))
        );
    }
    // A role outside the vocabulary is a contract violation (the T040
    // corrupted-storage branch drops such messages).
    assert!(serde_json::from_value::<AiMessageRole>(serde_json::json!("robot")).is_err());
}

/// A fully-loaded live message round-trips: the pass-through fields
/// carry their typed shapes under React's camelCase keys.
#[test]
fn a_chat_message_round_trips_its_typed_pass_through_fields() {
    let wire = serde_json::json!({
        "id": "m1",
        "role": "assistant",
        "content": "Here is the plan.",
        "reasoning": "the user asked for a plan",
        "questions": [{
            "id": "q1",
            "prompt": "Which database?",
            "options": [{ "id": "o1", "label": "shop" }, { "id": "o2", "label": "crm" }],
            "allowMultiple": true
        }],
        "toolCalls": [{
            "id": "call-1",
            "name": "query_tool",
            "arguments": "{\"sql\":\"select 1\"}"
        }],
        "toolCallId": "call-1",
        "cancelled": false,
        "status": "complete",
        "createdAt": "2026-01-01T00:00:00Z",
        "memoryUsed": [{
            "reference": "M1",
            "id": "mem-1",
            "subject": "prefer lowercase",
            "kind": "preference",
            "scope": "user",
            "score": 0.5
        }]
    });
    let message: AiChatMessage = decode(wire.clone());
    assert_eq!(message.role, AiMessageRole::Assistant);
    assert_eq!(
        message.reasoning.as_deref(),
        Some("the user asked for a plan")
    );
    assert_eq!(message.questions.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        message
            .questions
            .as_ref()
            .and_then(|questions| questions[0].allow_multiple),
        Some(true)
    );
    assert_eq!(
        message
            .tool_calls
            .as_ref()
            .map(|calls| calls[0].name.as_str()),
        Some("query_tool")
    );
    assert_eq!(message.tool_call_id.as_deref(), Some("call-1"));
    assert_eq!(message.status, Some(AiMessageStatus::Complete));
    assert_eq!(message.memory_used.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        message
            .memory_used
            .as_ref()
            .map(|memories| memories[0].reference.as_str()),
        Some("M1")
    );
    assert_eq!(serde_json::to_value(&message).ok(), Some(wire));
}

/// A bare message keeps the T040 wire spelling exactly: required keys
/// only, every optional key absent.
#[test]
fn a_bare_chat_message_matches_the_t040_wire_bytes() {
    let message = AiChatMessage::new(AiMessageRole::User, "hello");
    assert_eq!(
        serde_json::to_value(&message).ok(),
        Some(serde_json::json!({ "role": "user", "content": "hello" }))
    );
    // And the folded-null rule: a stored explicit null reads as
    // absent (documented deviation from React's unchecked null).
    let folded: AiChatMessage = decode(serde_json::json!({
        "role": "assistant",
        "content": "r",
        "reasoning": null
    }));
    assert_eq!(folded.reasoning, None);
    assert_eq!(
        serde_json::to_value(&folded).ok(),
        Some(serde_json::json!({ "role": "assistant", "content": "r" }))
    );
    // A malformed pass-through value fails the message decode instead
    // of being carried unchecked (the drop policy's declared shape is
    // now the full twin).
    assert!(serde_json::from_value::<AiChatMessage>(serde_json::json!({
        "role": "assistant",
        "content": "r",
        "toolCalls": [{ "name": "t" }]
    }))
    .is_err());
}

/// The backend session family round-trips byte-identically to the
/// T040 mirrors to preserve the storage and IPC formats.
#[test]
fn a_session_detail_round_trips_the_t040_wire() {
    let wire = serde_json::json!({
        "id": "s1",
        "sessionKey": "conn-1::db",
        "connectionId": "conn-1",
        "database": "db",
        "title": "Saved conversation",
        "metadata": { "templateId": "default" },
        "messageCount": 1,
        "preview": "hello",
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-01T00:00:01Z",
        "lastAccessAt": "2026-01-01T00:00:01Z",
        "messages": [{
            "id": "m1",
            "role": "user",
            "content": "hello",
            "status": "complete",
            "metadata": { "reasoning": "thinking", "cancelled": true },
            "createdAt": "2026-01-01T00:00:00Z"
        }]
    });
    let detail: AiSessionDetail = decode(wire.clone());
    assert_eq!(detail.message_count, 1);
    assert_eq!(detail.messages[0].status, AiMessageStatus::Complete);
    assert_eq!(serde_json::to_value(&detail).ok(), Some(wire));
    // The summary projection keeps the base fields.
    let summary = detail.to_summary();
    assert_eq!(summary.id, "s1");
    assert_eq!(summary.session_key, "conn-1::db");
    assert_eq!(summary.message_count, 1);
    assert_eq!(summary.metadata, detail.metadata);
    assert_eq!(summary.preview, "hello");
}

#[test]
fn an_upsert_input_round_trips_the_append_spellings() {
    let wire = serde_json::json!({
        "sessionKey": "conn-1::db",
        "messages": [
            { "role": "user", "content": "hi" },
            { "id": "m2", "role": "assistant", "content": "r",
              "status": "failed", "createdAt": "2026-01-01T00:00:00Z",
              "metadata": { "cancelled": true } }
        ]
    });
    let input: AiSessionUpsertInput = decode(wire.clone());
    assert_eq!(input.append, None);
    assert_eq!(input.messages[0].id, None);
    assert_eq!(input.messages[1].status, Some(AiMessageStatus::Failed));
    assert_eq!(serde_json::to_value(&input).ok(), Some(wire));

    // The explicit replace spelling keeps the key present.
    let replace: AiSessionUpsertInput =
        decode(serde_json::json!({ "sessionKey": "k", "messages": [], "append": false }));
    assert_eq!(replace.append, Some(false));
}

#[test]
fn a_live_session_defaults_to_the_constructor_shape() {
    let session = AiChatSession::default();
    assert!(!session.is_streaming);
    assert_eq!(session.stream_content, "");
    assert_eq!(session.stream_reasoning, "");
    assert_eq!(session.stream_mcp_tool_name, None);
    assert_eq!(session.egress_summary, None);
    assert_eq!(session.stream_memory_used, None);
    assert_eq!(session.memory_used, None);
    assert!(session.loaded_skills.is_empty());
    assert_eq!(session.injection, None);
    assert_eq!(session.request_id, None);
    assert_eq!(session.attribution, None);
    assert!(session.messages.is_empty());
}

/// The attribution union round-trips React's discriminated spellings.
#[test]
fn attributions_round_trip_their_discriminated_spellings() {
    let independent: AiChatAttribution = decode(serde_json::json!({ "kind": "independent" }));
    assert_eq!(independent, AiChatAttribution::Independent);
    assert_eq!(
        serde_json::to_value(&independent).ok(),
        Some(serde_json::json!({ "kind": "independent" }))
    );

    let grant: AiChatAttribution = decode(serde_json::json!({
        "kind": "editorGrant",
        "grantId": "g-1",
        "editorSessionId": "editor-9"
    }));
    assert_eq!(
        grant,
        AiChatAttribution::EditorGrant {
            grant_id: "g-1".to_string(),
            editor_session_id: "editor-9".to_string()
        }
    );
    assert_eq!(
        serde_json::to_value(&grant).ok(),
        Some(serde_json::json!({
            "kind": "editorGrant",
            "grantId": "g-1",
            "editorSessionId": "editor-9"
        }))
    );
}

/// The preview cells keep the four scalar spellings (untagged), and
/// the context snapshot omits absent facts.
#[test]
fn preview_cells_and_context_snapshots_round_trip() {
    let wire = serde_json::json!({
        "columns": ["id", "name"],
        "rows": [
            ["1", 2.5, true, null],
            [null, "x", 7, false]
        ],
        "rowCount": 2,
        "elapsedMs": 31
    });
    let preview: AiChatResultPreview = decode(wire.clone());
    assert_eq!(preview.columns, vec!["id".to_string(), "name".to_string()]);
    assert_eq!(preview.rows[0][0], AiPreviewCell::String("1".to_string()));
    assert_eq!(preview.rows[0][2], AiPreviewCell::Bool(true));
    assert_eq!(preview.rows[0][3], AiPreviewCell::Null);
    // Number cells keep their exact wire spelling: the float stays a
    // float, the integer stays an integer (no 7 → 7.0 re-spelling).
    assert_eq!(
        serde_json::to_value(&preview.rows[0][1]).ok(),
        Some(serde_json::json!(2.5))
    );
    assert_eq!(
        serde_json::to_value(&preview.rows[1][2]).ok(),
        Some(serde_json::json!(7))
    );
    assert_eq!(preview.row_count, Some(2));
    assert_eq!(preview.elapsed_ms, Some(31));
    assert_eq!(serde_json::to_value(&preview).ok(), Some(wire));

    let snapshot: AiChatContextSnapshot = decode(serde_json::json!({
        "editorSql": "select 1",
        "lastError": "boom"
    }));
    assert_eq!(snapshot.editor_sql.as_deref(), Some("select 1"));
    assert_eq!(snapshot.selection, None);
    assert_eq!(snapshot.result_preview, None);
    assert_eq!(
        serde_json::to_value(&snapshot).ok(),
        Some(serde_json::json!({ "editorSql": "select 1", "lastError": "boom" }))
    );
}

#[test]
fn stream_payloads_round_trip() {
    let wire = serde_json::json!({
        "requestId": "req-1",
        "content": "partial",
        "reasoning": "step",
        "done": false,
        "usage": { "promptTokens": 10, "completionTokens": 5, "totalTokens": 15 },
        "toolCalls": [{ "id": "call-1", "name": "t", "arguments": "{}" }],
        "egressSummary": "shop",
        "memoryUsed": [{
            "reference": "M1", "id": "mem-1", "subject": "s",
            "kind": "glossary", "scope": "user", "score": 0.9
        }]
    });
    let chunk: StreamChunkPayload = decode(wire.clone());
    assert_eq!(chunk.request_id, "req-1");
    assert!(!chunk.done);
    assert_eq!(chunk.cancelled, None);
    assert_eq!(
        chunk.usage.as_ref().map(|usage| usage.total_tokens),
        Some(15)
    );
    assert_eq!(chunk.tool_calls.as_ref().map(Vec::len), Some(1));
    assert_eq!(chunk.egress_summary.as_deref(), Some("shop"));
    assert_eq!(chunk.memory_used.as_ref().map(Vec::len), Some(1));
    assert_eq!(serde_json::to_value(&chunk).ok(), Some(wire));

    // The terminal cancelled chunk: `done && cancelled`.
    let terminal: StreamChunkPayload = decode(serde_json::json!({
        "requestId": "req-1",
        "content": "",
        "done": true,
        "cancelled": true
    }));
    assert!(terminal.done);
    assert_eq!(terminal.cancelled, Some(true));
    assert_eq!(terminal.usage, None);

    let error: StreamErrorPayload =
        decode(serde_json::json!({ "requestId": "req-1", "error": "boom" }));
    assert_eq!(error.error, "boom");
}

/// Injection events and memory candidates carry the run's chips.
#[test]
fn injection_and_candidates_events_round_trip() {
    let event: AiChatInjectionEvent = decode(serde_json::json!({
        "requestId": "req-1",
        "snapshot": {
            "templateId": "default",
            "templateName": "Default",
            "templateHash": "h1",
            "hasConnectionNotes": true,
            "hasGlobalInstructions": false
        }
    }));
    assert_eq!(event.request_id, "req-1");
    let snapshot = event.snapshot;
    assert_eq!(snapshot.template_id.as_deref(), Some("default"));
    assert!(snapshot.has_connection_notes);
    assert!(!snapshot.has_global_instructions);

    let candidates: AiMemoryCandidatesEvent = decode(serde_json::json!({
        "requestId": "req-1",
        "candidates": [{
            "reference": "M1", "id": "mem-1", "subject": "s",
            "kind": "glossary", "scope": "user", "score": 0.9
        }]
    }));
    assert_eq!(candidates.candidates.len(), 1);
    assert_eq!(candidates.candidates[0].reference, "M1");
}

/// Loaded skills round-trip the partial shape the loader produces.
#[test]
fn loaded_skills_round_trip() {
    let wire = serde_json::json!({ "name": "sql helper", "loadedAt": "2026-01-01T00:00:00Z" });
    let skill: AiLoadedSkill = decode(wire.clone());
    assert_eq!(skill.name, "sql helper");
    assert_eq!(skill.id, None);
    assert_eq!(skill.source, None);
    assert_eq!(serde_json::to_value(&skill).ok(), Some(wire));
}

/// Tool results and question options keep their camelCase keys.
#[test]
fn tool_results_round_trip() {
    let result: AiToolResult =
        decode(serde_json::json!({ "toolCallId": "call-1", "content": "ok" }));
    assert_eq!(result.tool_call_id, "call-1");
    assert_eq!(
        serde_json::to_value(&result).ok(),
        Some(serde_json::json!({ "toolCallId": "call-1", "content": "ok" }))
    );
}
