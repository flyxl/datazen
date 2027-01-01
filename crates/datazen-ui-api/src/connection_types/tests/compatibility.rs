use super::*;

// ------------------------------------------------------------------
// Audit pins (T128-audit). The coder's 26 pins were probed with 16
// mutants: the literal tables, the null/absent two-state and the
// recursion held (every shuffle/camelCase/serde-rename mutant on a
// *tested* shape went red), but eleven mutants survived — the closed
// unions were open, `WebSocketTunnelConfig` was never serialized,
// `SavedTunnel`'s multi-word leg keys never appeared, required keys
// could silently grow serde defaults, the documented widths were
// unpinned, the HttpProxy `?:` skips were unobserved, and the crate-root
// re-export surface had no consumer to notice a shrink. Each pin below
// replays one surviving mutant's condition; tunnel pins live in tunnels.rs.
// ------------------------------------------------------------------

#[test]
fn plain_optional_fields_still_accept_explicit_nulls_on_input() {
    // The `?:` (skip) family writes absence, but a peer that sends
    // `"comment": null` (or any `null`-valued `?:` key) must still
    // decode: `Option` accepts both states on the way in — only the
    // re-emission differs from the `?: | null` family.
    let column: ColumnSchema = decode(serde_json::json!({
        "name": "id",
        "dataType": "integer",
        "nullable": false,
        "defaultValue": null,
        "isPrimaryKey": null,
        "isAutoIncrement": null,
        "comment": null,
    }));
    assert_eq!(
        column,
        ColumnSchema {
            name: "id".into(),
            data_type: "integer".into(),
            nullable: false,
            default_value: None,
            is_primary_key: None,
            is_auto_increment: None,
            comment: None,
        }
    );
    // And the wire the facade itself re-emits is the absent-key one.
    assert!(encode(&column).get("comment").is_none());
    assert!(encode(&column).get("isPrimaryKey").is_none());
}

#[test]
fn the_literal_unions_stay_closed() {
    // TS's closed string-literal unions are compile-time contracts; the
    // runtime mirror is serde refusing a non-member literal. The
    // near-misses below are spellings a widened enum would gladly
    // accept — the audit's surviving mutants were a sixth `TableType`
    // variant and a `none` `SavedTunnelKind`, both invisible to the
    // positive literal tables above.
    fn rejects<T: serde::de::DeserializeOwned>(literal: &str) {
        assert!(
            serde_json::from_value::<T>(serde_json::json!(literal)).is_err(),
            "`{literal}` must not decode into the closed React union"
        );
    }
    rejects::<TableType>("materialized_view");
    rejects::<TableType>("foreignTable");
    rejects::<TableType>("matview");
    rejects::<SslMode>("verify-ca");
    rejects::<SslMode>("verify_full");
    // `table`/`view` are the ObjectKind *superset's* members — this
    // facade's five literals are the non-relation kinds only.
    rejects::<DatabaseObjectKind>("table");
    rejects::<DatabaseObjectKind>("view");
    rejects::<SshAuthMethod>("privateKey");
    rejects::<SshAuthMethod>("private-key");
    // `webSocket` is what camelCase rename would spell — the React
    // literal is flat `websocket`.
    rejects::<TunnelKind>("webSocket");
    rejects::<TunnelKind>("http_proxy");
    rejects::<HttpProxyScheme>("ws");
    rejects::<WebSocketMode>("datazen-v1");
    rejects::<WebSocketMode>("rawBinary");
    // `Exclude<TunnelKind, 'none'>`: a stored tunnel is never `none`.
    rejects::<SavedTunnelKind>("none");
    rejects::<ForeignKeyDeferrability>("deferrable");
    rejects::<ForeignKeyDeferrability>("not_deferrable");
}

#[test]
fn required_keys_stay_required_on_the_wire() {
    // A field React declares without `?` must not grow a serde default:
    // the audit's surviving mutant defaulted `sslMode` (with a Default
    // impl on the enum) and every test stayed green. TS's required
    // marker is a wire contract, not a suggestion.
    let missing_ssl = serde_json::json!({
        "id": "c1",
        "name": "n",
        "databaseType": "postgresql",
    });
    assert!(serde_json::from_value::<ConnectionConfig>(missing_ssl).is_err());
    let missing_type = serde_json::json!({
        "name": "users",
        "schema": null,
        "rowCount": null,
    });
    assert!(serde_json::from_value::<TableInfo>(missing_type).is_err());
    // `children` is required (an empty plan node still carries `[]`) —
    // the recursion's termination is part of the shape.
    let missing_children = serde_json::json!({
        "id": "1",
        "label": "Aggregate",
        "details": [],
    });
    assert!(serde_json::from_value::<ExplainPlanNode>(missing_children).is_err());
    let missing_ms = serde_json::json!({
        "id": "q1",
        "connectionId": "c1",
        "database": "app",
        "schema": null,
        "sql": "SELECT 1",
        "executedAt": "2026-01-02T03:04:05Z",
        "success": true,
    });
    assert!(serde_json::from_value::<QueryHistoryEntry>(missing_ms).is_err());
}

#[test]
fn the_documented_widths_are_pinned_at_their_boundaries() {
    // Every width below is the module's documented mirror rule, not the
    // TS `number` (which is unbounded): mutating any of them slipped
    // through the coder's pins, which never left the narrowed range.

    // Ports are the u16 driver-api twin width: one past the TCP range
    // must be rejected — on the connection, the SSH leg and the proxy.
    let over = serde_json::json!({
        "id": "c1",
        "name": "n",
        "databaseType": "postgresql",
        "sslMode": "disable",
        "port": 65536,
    });
    assert!(serde_json::from_value::<ConnectionConfig>(over).is_err());
    let over = serde_json::json!({
        "enabled": true,
        "host": "bastion.example.com",
        "port": 65536,
        "username": "deploy",
        "authMethod": "password",
    });
    assert!(serde_json::from_value::<SshTunnelConfig>(over).is_err());
    let over = serde_json::json!({
        "enabled": true,
        "host": "proxy.example.com",
        "port": 65536,
        "scheme": "http",
    });
    assert!(serde_json::from_value::<HttpProxyTunnelConfig>(over).is_err());

    // Catalog row counts are i64 because estimates go negative
    // (PG `reltuples` is -1 until ANALYZE); u64 would reject the
    // backend's own payload.
    let info: TableInfo = decode(serde_json::json!({
        "name": "users",
        "schema": null,
        "tableType": "table",
        "rowCount": -1,
    }));
    assert_eq!(info.row_count, Some(-1));
    assert_eq!(encode(&info)["rowCount"], -1);

    // The ms clock is u64: `u32::MAX + 1` is a real 49-day elapsed
    // window — and 4_000_000_000, the coder's pin, is not past u32
    // at all.
    let entry: QueryHistoryEntry = decode(serde_json::json!({
        "id": "q1",
        "connectionId": "c1",
        "database": "app",
        "schema": null,
        "sql": "SELECT 1",
        "executedAt": "2026-01-02T03:04:05Z",
        "executionTimeMs": 4_294_967_296u64,
        "success": true,
    }));
    assert_eq!(entry.execution_time_ms, 4_294_967_296);
    assert_eq!(encode(&entry)["executionTimeMs"], 4_294_967_296u64);

    // File sizes are u64: a 5 GB context file overflows u32.
    let file = ContextEntry {
        name: "big.sql".into(),
        path: "/p/big.sql".into(),
        is_dir: false,
        size: Some(5_000_000_000),
        children: None,
    };
    assert_eq!(encode(&file)["size"], 5_000_000_000u64);
    let back: ContextEntry = decode(encode(&file));
    assert_eq!(back, file);
}

#[test]
fn the_connection_vocabulary_is_reexported_at_the_crate_root() {
    // `crate::` paths only — a dropped root re-export stops this file
    // from compiling instead of silently shrinking the facade (the
    // same pin style as `chart_types`'). The audit's surviving mutant
    // removed two names from `pub use connection_types::{…}` and the
    // whole suite stayed green, because nothing consumes the names
    // through the root yet.
    fn resolves<T>() {}
    resolves::<crate::ConnectionConfig>();
    resolves::<crate::ContextEntry>();
    resolves::<crate::DatabaseObject>();
    resolves::<crate::DatabaseObjectKind>();
    resolves::<crate::DatabaseType>();
    resolves::<crate::DriverCapabilities>();
    resolves::<crate::ExplainPlanDetail>();
    resolves::<crate::ExplainPlanNode>();
    resolves::<crate::ExplainResult>();
    resolves::<crate::ForeignKeyDeferrability>();
    resolves::<crate::ForeignKeyInfo>();
    resolves::<crate::ForeignKeyTargetRef>();
    resolves::<crate::ForeignKeyTargetResolution>();
    resolves::<crate::HttpProxyScheme>();
    resolves::<crate::HttpProxyTunnelConfig>();
    resolves::<crate::IndexInfo>();
    resolves::<crate::PrivilegeGrant>();
    resolves::<crate::QueryHistoryEntry>();
    resolves::<crate::ResolveForeignKeyTargetsRequest>();
    resolves::<crate::SavedTunnel>();
    resolves::<crate::SavedTunnelKind>();
    resolves::<crate::ServerInfo>();
    resolves::<crate::SshAuthMethod>();
    resolves::<crate::SshTunnelConfig>();
    resolves::<crate::SslMode>();
    resolves::<crate::TableInfo>();
    resolves::<crate::TableSchema>();
    resolves::<crate::TableType>();
    resolves::<crate::TunnelKind>();
    resolves::<crate::Value>();
    resolves::<crate::WebSocketMode>();
    resolves::<crate::WebSocketTunnelConfig>();
    // …and one live decode through the root path keeps the pin honest.
    let info: crate::TableInfo = decode(serde_json::json!({
        "name": "users",
        "schema": null,
        "tableType": "view",
        "rowCount": null,
    }));
    assert_eq!(info.table_type, crate::TableType::View);
}
