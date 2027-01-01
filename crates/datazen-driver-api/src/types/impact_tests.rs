use super::*;
use serde_json::{json, Value};

// Keep the previous wire-shape comparison as an independent migration oracle.
fn json_oracle(this: &ConnectionConfig, proposed: &ConnectionConfig) -> ConnectionEditImpact {
    use ConnectionEditImpact::*;
    fn without_keys(value: &mut serde_json::Map<String, serde_json::Value>, keys: &[&str]) {
        for key in keys {
            value.remove(*key);
        }
    }
    let (Ok(serde_json::Value::Object(mut old)), Ok(serde_json::Value::Object(mut new))) =
        (serde_json::to_value(this), serde_json::to_value(proposed))
    else {
        return ConfirmationRequired;
    };
    // The desktop object-filter preference only changes which Navigator
    // rows are rendered. It is stored beside driver options for persistence,
    // but cannot alter the effective connection target or access scope.
    // Keep every other opaque option guarded because it may affect routing.
    fn without_object_filter(fields: &mut serde_json::Map<String, serde_json::Value>) {
        let empty = match fields.get_mut("options") {
            Some(serde_json::Value::Object(options)) => {
                options.remove("objectFilter");
                options.is_empty()
            }
            Some(serde_json::Value::Null) => true,
            _ => false,
        };
        if empty {
            fields.remove("options");
        }
    }
    without_object_filter(&mut old);
    without_object_filter(&mut new);
    let presentation = [
        "name",
        "colorTag",
        "group",
        "pinned",
        "lastConnectedAt",
        "serverVersion",
    ];
    without_keys(&mut old, &presentation);
    without_keys(&mut new, &presentation);
    if old == new {
        return PresentationOnly;
    }
    // Do not remove the username: a new auth principal can change the
    // default schema or access scope on the same host.
    let reconnect = ["password", "connectionTimeout", "maxPoolSize"];
    without_keys(&mut old, &reconnect);
    without_keys(&mut new, &reconnect);
    // A transport password rotation is not a routing change. Strip only
    // typed password/passphrase fields, never the principal, host, port,
    // key path, opaque headers, options, or an independently named tunnel.
    fn without_transport_passwords(fields: &mut serde_json::Map<String, serde_json::Value>) {
        let mut hop = fields.get_mut("sshTunnel");
        while let Some(serde_json::Value::Object(ssh)) = hop {
            without_keys(ssh, &["password", "passphrase"]);
            hop = ssh.get_mut("jump");
        }
        if let Some(serde_json::Value::Object(proxy)) = fields.get_mut("httpProxyTunnel") {
            without_keys(proxy, &["password"]);
        }
    }
    without_transport_passwords(&mut old);
    without_transport_passwords(&mut new);
    if old == new {
        ReconnectRequired
    } else {
        ConfirmationRequired
    }
}

fn fixture() -> Value {
    let mut ssh = json!({
        "enabled":true,"host":"loopback","port":22,"username":"fixture-user",
        "authMethod":"password","password":"synthetic-ssh","privateKeyPath":null,
        "passphrase":"synthetic-phrase","jump":null
    });
    ssh["jump"] = ssh.clone();
    json!({
        "id":"fixture-id","name":"Fixture","databaseType":"fixture-driver",
        "host":"loopback","port":1234,"database":"catalog-b","schema":"schema-b",
        "username":"fixture-user","password":"synthetic-password","sslMode":"require",
        "connectionTimeout":30,"maxPoolSize":10,"sshTunnel":ssh,"tunnelKind":"ssh",
        "tunnelId":"fixture-tunnel","httpProxyTunnel":{
            "enabled":true,"host":"loopback","port":80,"scheme":"https","username":"proxy-user",
            "password":"synthetic-proxy","headers":{"X-Fixture":"a"},"connectTimeoutSecs":30
        },"websocketTunnel":{
            "enabled":true,"url":"wss://loopback.invalid","authToken":"synthetic-token",
            "headers":{"X-Fixture":"a"},"connectTimeoutSecs":30,"pingIntervalSecs":30,"mode":"datazen_v1"
        },"colorTag":"red","group":"Fixture Group","lastConnectedAt":"date-a",
        "serverVersion":"v1","options":{"driverRoute":{"x":"same"},"objectFilter":{"filter":"a"}},
        "readOnly":false,"pinned":false
    })
}

#[test]
fn every_edit_field_matches_previous_impact_and_preserves_safety() {
    use ConnectionEditImpact::*;
    let base = fixture();
    let config: ConnectionConfig = serde_json::from_value(base.clone()).unwrap();
    let cases = [
        ("/id", json!("other"), ConfirmationRequired),
        ("/name", json!("other"), PresentationOnly),
        ("/databaseType", json!("other"), ConfirmationRequired),
        ("/host", json!("other"), ConfirmationRequired),
        ("/port", json!(1235), ConfirmationRequired),
        ("/database", json!("other"), ConfirmationRequired),
        ("/schema", Value::Null, ConfirmationRequired),
        ("/username", json!("other"), ConfirmationRequired),
        ("/password", Value::Null, ReconnectRequired),
        ("/sslMode", json!("verifyFull"), ConfirmationRequired),
        ("/connectionTimeout", json!(90), ReconnectRequired),
        ("/maxPoolSize", json!(1), ReconnectRequired),
        ("/sshTunnel", Value::Null, ConfirmationRequired),
        ("/sshTunnel/enabled", json!(false), ConfirmationRequired),
        ("/sshTunnel/host", json!("other"), ConfirmationRequired),
        ("/sshTunnel/port", json!(23), ConfirmationRequired),
        ("/sshTunnel/username", json!("other"), ConfirmationRequired),
        ("/sshTunnel/authMethod", json!("key"), ConfirmationRequired),
        ("/sshTunnel/password", json!("other"), ReconnectRequired),
        (
            "/sshTunnel/privateKeyPath",
            json!("other"),
            ConfirmationRequired,
        ),
        ("/sshTunnel/passphrase", Value::Null, ReconnectRequired),
        ("/sshTunnel/jump", Value::Null, ConfirmationRequired),
        ("/sshTunnel/jump/host", json!("other"), ConfirmationRequired),
        (
            "/sshTunnel/jump/password",
            json!("other"),
            ReconnectRequired,
        ),
        ("/sshTunnel/jump/passphrase", Value::Null, ReconnectRequired),
        ("/tunnelKind", json!("httpProxy"), ConfirmationRequired),
        ("/tunnelId", Value::Null, ConfirmationRequired),
        ("/httpProxyTunnel", Value::Null, ConfirmationRequired),
        (
            "/httpProxyTunnel/enabled",
            json!(false),
            ConfirmationRequired,
        ),
        (
            "/httpProxyTunnel/host",
            json!("other"),
            ConfirmationRequired,
        ),
        ("/httpProxyTunnel/port", json!(81), ConfirmationRequired),
        (
            "/httpProxyTunnel/scheme",
            json!("http"),
            ConfirmationRequired,
        ),
        (
            "/httpProxyTunnel/username",
            json!("other"),
            ConfirmationRequired,
        ),
        (
            "/httpProxyTunnel/password",
            json!("other"),
            ReconnectRequired,
        ),
        (
            "/httpProxyTunnel/headers",
            Value::Null,
            ConfirmationRequired,
        ),
        (
            "/httpProxyTunnel/connectTimeoutSecs",
            json!(31),
            ConfirmationRequired,
        ),
        ("/websocketTunnel", Value::Null, ConfirmationRequired),
        (
            "/websocketTunnel/enabled",
            json!(false),
            ConfirmationRequired,
        ),
        ("/websocketTunnel/url", json!("other"), ConfirmationRequired),
        (
            "/websocketTunnel/authToken",
            json!("other"),
            ConfirmationRequired,
        ),
        (
            "/websocketTunnel/headers",
            Value::Null,
            ConfirmationRequired,
        ),
        (
            "/websocketTunnel/connectTimeoutSecs",
            json!(31),
            ConfirmationRequired,
        ),
        (
            "/websocketTunnel/pingIntervalSecs",
            json!(31),
            ConfirmationRequired,
        ),
        (
            "/websocketTunnel/mode",
            json!("raw_binary"),
            ConfirmationRequired,
        ),
        ("/colorTag", Value::Null, PresentationOnly),
        ("/group", Value::Null, PresentationOnly),
        ("/lastConnectedAt", Value::Null, PresentationOnly),
        ("/serverVersion", Value::Null, PresentationOnly),
        (
            "/options/objectFilter",
            json!({"other":[1,2]}),
            PresentationOnly,
        ),
        (
            "/options/driverRoute",
            json!({"x":"other"}),
            ConfirmationRequired,
        ),
        ("/options", Value::Null, ConfirmationRequired),
        ("/readOnly", json!(true), ConfirmationRequired),
        ("/pinned", json!(true), PresentationOnly),
    ];
    let mut variants = vec![config.clone()];
    for (path, replacement, expected) in cases {
        let mut candidate = base.clone();
        *candidate.pointer_mut(path).unwrap() = replacement;
        let proposed: ConnectionConfig = serde_json::from_value(candidate).unwrap();
        assert_eq!(config.classify_edit(&proposed), expected, "field {path}");
        assert_eq!(
            proposed.classify_edit(&config),
            expected,
            "reverse field {path}"
        );
        assert_eq!(
            json_oracle(&config, &proposed),
            expected,
            "old field {path}"
        );
        variants.push(proposed);
    }
    // Composition matters: authority changes cannot be hidden by simultaneous
    // reconnect-only or presentation changes, and equality is symmetric.
    for (i, left) in variants.iter().enumerate() {
        for (j, right) in variants.iter().enumerate() {
            assert_eq!(
                left.classify_edit(right),
                json_oracle(left, right),
                "matrix {i},{j}"
            );
        }
    }
}

#[test]
fn opaque_options_ignore_only_the_explicit_presentation_filter() {
    use ConnectionEditImpact::*;
    let mut variants = vec![];
    for options in [
        Value::Null,
        json!({}),
        json!({"objectFilter":null}),
        json!({"objectFilter":{"a":"b"}}),
    ] {
        let mut value = fixture();
        value["options"] = options;
        variants.push(serde_json::from_value::<ConnectionConfig>(value).unwrap());
    }
    for left in &variants {
        for right in &variants {
            assert_eq!(left.classify_edit(right), PresentationOnly);
            assert_eq!(left.classify_edit(right), json_oracle(left, right));
        }
    }
    let mut base = fixture();
    base["options"] = json!({"objectFilter":null,"unknown":null});
    let opaque: ConnectionConfig = serde_json::from_value(base).unwrap();
    for no_opaque in &variants {
        assert_eq!(no_opaque.classify_edit(&opaque), ConfirmationRequired);
        assert_eq!(opaque.classify_edit(no_opaque), ConfirmationRequired);
    }
}
