use super::*;


#[test]
fn plain_optional_fields_still_accept_explicit_nulls_on_input() {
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
    assert!(encode(&column).get("comment").is_none());
    assert!(encode(&column).get("isPrimaryKey").is_none());
}

#[test]
fn the_literal_unions_stay_closed() {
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
    rejects::<DatabaseObjectKind>("table");
    rejects::<DatabaseObjectKind>("view");
    rejects::<SshAuthMethod>("privateKey");
    rejects::<SshAuthMethod>("private-key");
    rejects::<TunnelKind>("webSocket");
    rejects::<TunnelKind>("http_proxy");
    rejects::<HttpProxyScheme>("ws");
    rejects::<WebSocketMode>("datazen-v1");
    rejects::<WebSocketMode>("rawBinary");
    rejects::<SavedTunnelKind>("none");
    rejects::<ForeignKeyDeferrability>("deferrable");
    rejects::<ForeignKeyDeferrability>("not_deferrable");
}

#[test]
fn required_keys_stay_required_on_the_wire() {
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

    let info: TableInfo = decode(serde_json::json!({
        "name": "users",
        "schema": null,
        "tableType": "table",
        "rowCount": -1,
    }));
    assert_eq!(info.row_count, Some(-1));
    assert_eq!(encode(&info)["rowCount"], -1);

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
    let info: crate::TableInfo = decode(serde_json::json!({
        "name": "users",
        "schema": null,
        "tableType": "view",
        "rowCount": null,
    }));
    assert_eq!(info.table_type, crate::TableType::View);
}
