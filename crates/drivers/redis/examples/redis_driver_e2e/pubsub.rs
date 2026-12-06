//! Exercise the production driver event outlet using messages from real Redis.

use std::{sync::Arc, time::Duration};

use datazen_driver_api::{ConnectionConfig, DriverEvent, DriverEventOutlet, DriverEventSink};
use datazen_driver_redis::RedisPubSubOutlet;
use serde_json::json;
use tokio::sync::mpsc;

use super::Journey;

struct Sink(mpsc::UnboundedSender<DriverEvent>);

impl DriverEventSink for Sink {
    fn emit(&self, event: &DriverEvent) {
        let _ = self.0.send(event.clone());
    }
}

pub async fn run(j: &mut Journey<'_>, config_id: &str) {
    let (sender, mut events) = mpsc::unbounded_channel();
    RedisPubSubOutlet.install(Arc::new(Sink(sender)));
    let invalid = j
        .driver
        .execute_command(
            j.handle,
            "pubsub_subscribe",
            json!({"channels":[" "],"patterns":[" "]}),
        )
        .await
        .unwrap_err();
    assert!(invalid.to_string().contains("channel or pattern"));
    let invalid = j
        .driver
        .execute_command(
            j.handle,
            "pubsub_publish",
            json!({"channel":" ", "message":"never sent"}),
        )
        .await
        .unwrap_err();
    assert!(invalid.to_string().contains("channel is required"));

    let id = j
        .command(
            "pubsub_subscribe",
            json!({
                "channels":[" contract:event:text ",""],
                "patterns":[" contract:event:binary:* "]
            }),
        )
        .await;
    let id = id.as_str().unwrap();
    let listed = j.command("pubsub_list_subscriptions", json!({})).await;
    assert_eq!(
        listed["subscriptions"],
        json!([{
            "subscriptionId":id,"channels":["contract:event:text"],"patterns":["contract:event:binary:*"]
        }])
    );
    assert_eq!(
        j.command(
            "pubsub_publish",
            json!({
                "channel":" contract:event:text ","message":"真实 Redis"
            })
        )
        .await,
        1
    );
    let binary_channel = "contract:event:binary:1";
    let count: u64 = redis::cmd("PUBLISH")
        .arg(binary_channel)
        .arg(&[0xff_u8, b'!'][..])
        .query_async(&mut j.oracle)
        .await
        .unwrap();
    assert_eq!(count, 1);
    for (channel, payload) in [
        ("contract:event:text", "真实 Redis"),
        (binary_channel, "�!"),
    ] {
        let event = tokio::time::timeout(Duration::from_secs(4), events.recv())
            .await
            .expect("Redis message must reach host event sink")
            .unwrap();
        assert_eq!(event.name, "redis-pubsub-message");
        assert_eq!(event.payload["connectionId"], config_id);
        assert_eq!(event.payload["subscriptionId"], id);
        assert_eq!(event.payload["channel"], channel);
        assert_eq!(event.payload["payload"], payload);
        assert!(event.payload["ts"].as_u64().unwrap() > 0);
    }
    let stats = j.command("pubsub_stats", json!({})).await;
    assert_eq!(stats["totalMessages"], 2);
    assert_eq!(stats["byChannel"][binary_channel], 1);
    assert_eq!(stats["byChannel"]["contract:event:text"], 1);
    assert_eq!(
        j.command("pubsub_unsubscribe", json!({"subscription_id":id}))
            .await["ok"],
        true
    );
    assert_eq!(
        j.command("pubsub_list_subscriptions", json!({})).await["subscriptions"],
        json!([])
    );
    let gone = j
        .driver
        .execute_command(j.handle, "pubsub_unsubscribe", json!({"subscriptionId":id}))
        .await
        .unwrap_err();
    assert!(gone.to_string().contains("subscription not found"));
    let channel = "contract:event:scoped:direct";
    let pattern = "contract:event:scoped:pattern:*";
    let matching_channel = "contract:event:scoped:pattern:one";
    let first = j.command("pubsub_subscribe", json!({"channels":[channel]})).await;
    let second = j.command("pubsub_subscribe", json!({"patterns":[pattern]})).await;
    assert_ne!(first, second);
    let listed = j.command("pubsub_list_subscriptions", json!({})).await;
    assert_eq!(listed["subscriptions"].as_array().unwrap().len(), 2);
    let emit = |channel: &str| {
        let mut command = redis::cmd("PUBLISH");
        command.arg(channel).arg("scoped fixture");
        command
    };
    let count: u64 = emit(channel).query_async(&mut j.oracle).await.unwrap();
    assert_eq!(count, 1);
    let event = tokio::time::timeout(Duration::from_secs(4), events.recv())
        .await.unwrap().unwrap();
    assert_eq!(event.payload["connectionId"], config_id);
    assert_eq!(event.payload["subscriptionId"], first);
    assert_eq!(event.payload["channel"], channel);

    assert_eq!(j.command("pubsub_unsubscribe", json!({"subscriptionId":first})).await["ok"], true);
    assert_eq!(j.command("pubsub_list_subscriptions", json!({})).await["subscriptions"],
        json!([{"subscriptionId":second,"channels":[],"patterns":[pattern]}]));
    let count: u64 = emit(channel).query_async(&mut j.oracle).await.unwrap();
    assert_eq!(count, 0);
    let count: u64 = emit(matching_channel).query_async(&mut j.oracle).await.unwrap();
    assert_eq!(count, 1);
    let event = tokio::time::timeout(Duration::from_secs(4), events.recv())
        .await.unwrap().unwrap();
    assert_eq!(event.payload["connectionId"], config_id);
    assert_eq!(event.payload["subscriptionId"], second);
    assert_eq!(event.payload["channel"], matching_channel);
    assert_eq!(j.command("pubsub_unsubscribe", json!({"subscriptionId":second})).await["ok"], true);
    let count: u64 = emit(matching_channel).query_async(&mut j.oracle).await.unwrap();
    assert_eq!(count, 0);
    let ids_in = |line: &str| {
        line.lines()
            .filter_map(|row| {
                row.split_whitespace()
                    .find_map(|field| field.strip_prefix("id="))
                    .map(str::to_owned)
            })
            .collect::<std::collections::BTreeSet<_>>()
    };
    let before = ids_in(
        &j.read::<String>("CLIENT", &["LIST", "TYPE", "PUBSUB"])
            .await,
    );
    let reconnect_channel = "contract:event:disconnect";
    j.command("pubsub_subscribe", json!({"channels":[reconnect_channel]}))
        .await;
    let after = ids_in(
        &j.read::<String>("CLIENT", &["LIST", "TYPE", "PUBSUB"])
            .await,
    );
    let ids: Vec<_> = after.difference(&before).map(String::as_str).collect();
    assert_eq!(
        ids.len(),
        1,
        "only this fixture's just-opened subscription may be closed"
    );
    assert_eq!(j.read::<u64>("CLIENT", &["KILL", "ID", ids[0]]).await, 1);
    tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            let active = j.command("pubsub_list_subscriptions", json!({})).await;
            if active["subscriptions"] == json!([]) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a socket Redis closed must disappear from subscription state");
    assert_eq!(
        j.read::<u64>("PUBLISH", &[reconnect_channel, "not delivered"])
            .await,
        0
    );
}

/// The invocation guard in run_cli verifies the disposable fixture nonce first.
pub async fn authorized_ack(j: &mut Journey<'_>, cfg: &ConnectionConfig, nonce: &str) {
    let user = "contract-pubsub-reader";
    let secret = format!("pubsub-{nonce}");
    let password_rule = format!(">{secret}");
    let allowed = "contract:ack:allowed";
    let pattern = "contract:ack:pattern:*";
    let denied = "contract:ack:unavailable";
    let expected: String = j.read("ACL", &["SETUSER", user, "reset", "on", &password_rule,
        "~*", "+@all", "-publish", "resetchannels", "&contract:ack:allowed",
        "&contract:ack:pattern:*"]).await;
    assert_eq!(expected, "OK");
    let mut config = cfg.clone();
    config.id = "contract-pubsub-reader-connection".into();
    config.username = Some(user.into());
    config.password = Some(secret);
    let handle = j.driver.connect(&config).await.unwrap();

    let accepted = j.driver.execute_command(&handle, "pubsub_subscribe",
        json!({"channels":[allowed],"patterns":[pattern]})).await.unwrap().data;
    assert!(accepted.is_string());
    let response = j.driver.execute_command(&handle, "pubsub_list_subscriptions", json!({})).await.unwrap().data;
    assert_eq!(response["subscriptions"], json!([{"subscriptionId":accepted,"channels":[allowed],"patterns":[pattern]}]));
    j.driver.execute_command(&handle, "pubsub_unsubscribe", json!({"subscriptionId":accepted})).await.unwrap();

    // The permitted first target is acknowledged on a fresh socket; refusal
    // of the second target must fail the complete group and close that socket.
    let refused = j.driver.execute_command(&handle, "pubsub_subscribe",
        json!({"channels":[allowed, denied]})).await;
    assert!(refused.is_err());
    let response = j.driver.execute_command(&handle, "pubsub_list_subscriptions", json!({})).await.unwrap().data;
    assert_eq!(response["subscriptions"], json!([]));
    tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            let (_name, subscribers): (String, u64) = j.read("PUBSUB", &["NUMSUB", allowed]).await;
            if subscribers == 0 { break; }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }).await.expect("the partially acknowledged socket must be gone");
    j.driver.disconnect(&handle).await.unwrap();
    let removed: usize = j.read("ACL", &["DELUSER", user]).await;
    assert_eq!(removed, 1);
}
