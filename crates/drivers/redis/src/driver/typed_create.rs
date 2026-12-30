//! Create-only initial collection value. The dedicated socket is intentionally
//! dropped on every exit, including timeout before/after EXEC.
use super::{RedisConn, RedisDriver};
use crate::connect::{
    client::open_dedicated_create_socket, plan::StandalonePlan, ConnectionPlan, RedisLiveConn,
};
use datazen_driver_api::{ConnectionHandle, DriverError};
use redis::{aio::MultiplexedConnection, Cmd, Value};
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::types::CreateStatus as Status;

#[derive(Serialize)]
pub(crate) struct Outcome {
    status: Status,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Initial {
    Hash { field: String, value: String },
    List { element: String },
    Set { member: String },
    Zset { member: String, score: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    db_index: u32,
    key: String,
    initial: Initial,
}

fn invalid() -> DriverError {
    DriverError::InvalidConfig("Invalid Redis typed create request.".into())
}

fn bounded(text: &str, cap: usize) -> bool {
    text.len() <= cap && !text.chars().any(char::is_control)
}

impl Input {
    fn command(&self) -> Result<Cmd, DriverError> {
        if self.key.is_empty() || !bounded(&self.key, 1024) {
            return Err(invalid());
        }
        let mut cmd = redis::cmd(match &self.initial {
            Initial::Hash { .. } => "HSET",
            Initial::List { .. } => "RPUSH",
            Initial::Set { .. } => "SADD",
            Initial::Zset { .. } => "ZADD",
        });
        cmd.arg(&self.key);
        match &self.initial {
            Initial::Hash { field, value } if bounded(field, 4096) && bounded(value, 4096) => {
                cmd.arg(field).arg(value)
            }
            Initial::List { element } if bounded(element, 4096) => cmd.arg(element),
            Initial::Set { member } if bounded(member, 4096) => cmd.arg(member),
            Initial::Zset { member, score }
                if bounded(member, 4096)
                    && bounded(score, 128)
                    && score.parse::<f64>().is_ok_and(f64::is_finite) =>
            {
                cmd.arg(score).arg(member)
            }
            _ => return Err(invalid()),
        };
        Ok(cmd)
    }
}

fn standalone(conn: &RedisConn) -> Option<&StandalonePlan> {
    match (&conn.plan, &conn.live) {
        (ConnectionPlan::Standalone(plan), RedisLiveConn::Standalone(_))
            if !conn.read_only && !plan.tls.prefer_fallback =>
        {
            Some(plan)
        }
        _ => None,
    }
}

fn before_exec() -> DriverError {
    // An ACL/server error may contain user text; do not relay raw Redis errors.
    DriverError::QueryFailed("Redis could not prepare the typed create; no EXEC was sent.".into())
}

fn exec_result(reply: Value) -> Status {
    match reply {
        Value::Nil => Status::Conflict,
        Value::Array(items) if items.as_slice() == [Value::Int(1)] => Status::Created,
        _ => Status::Unknown,
    }
}

async fn stage(conn: &mut MultiplexedConnection, key: &str, cmd: Cmd) -> Result<bool, DriverError> {
    if redis::cmd("WATCH")
        .arg(key)
        .query_async::<Value>(conn)
        .await
        .map_err(|_| before_exec())?
        != Value::Okay
    {
        return Err(before_exec());
    }
    match redis::cmd("EXISTS")
        .arg(key)
        .query_async::<Value>(conn)
        .await
        .map_err(|_| before_exec())?
    {
        Value::Int(0) => {}
        Value::Int(1) => return Ok(false),
        _ => return Err(before_exec()),
    }
    if redis::cmd("MULTI")
        .query_async::<Value>(conn)
        .await
        .map_err(|_| before_exec())?
        != Value::Okay
    {
        return Err(before_exec());
    }
    match cmd
        .query_async::<Value>(conn)
        .await
        .map_err(|_| before_exec())?
    {
        Value::SimpleString(queued) if queued == "QUEUED" => Ok(true),
        _ => Err(before_exec()),
    }
}

impl RedisDriver {
    pub(crate) async fn typed_create_supported(
        &self,
        handle: &ConnectionHandle,
    ) -> Result<bool, DriverError> {
        let connections = self.connections.read().await;
        let conn = connections
            .get(&handle.pool_id)
            .ok_or_else(|| DriverError::ConnectionFailed("Redis connection not found.".into()))?;
        Ok(standalone(conn).is_some())
    }

    pub(crate) async fn create_key_typed(
        &self,
        handle: &ConnectionHandle,
        db: u32,
        wire: &serde_json::Value,
    ) -> Result<Outcome, DriverError> {
        let input: Input = serde_json::from_value(wire.clone()).map_err(|_| invalid())?;
        if input.db_index != db {
            return Err(invalid());
        }
        let cmd = input.command()?;
        // Keep the handle from being closed/replaced while the private write
        // runs. This never borrows the multiplexed live session socket.
        let connections = self.connections.read().await;
        let attached = connections
            .get(&handle.pool_id)
            .ok_or_else(|| DriverError::ConnectionFailed("Redis connection not found.".into()))?;
        let Some(plan) = standalone(attached) else {
            return Ok(Outcome {
                status: Status::Unsupported,
            });
        };
        let mut conn = open_dedicated_create_socket(plan, db)
            .await
            .map_err(|_| before_exec())?;
        if !tokio::time::timeout(Duration::from_secs(6), stage(&mut conn, &input.key, cmd))
            .await
            .map_err(|_| before_exec())??
        {
            return Ok(Outcome {
                status: Status::AlreadyExists,
            });
        }
        let exec = redis::cmd("EXEC");
        // Once EXEC may be sent, neither error nor timeout proves absence.
        // Do not reuse this socket, retry the write, or infer a conflict.
        let status = match tokio::time::timeout(
            Duration::from_secs(6),
            exec.query_async::<Value>(&mut conn),
        )
        .await
        {
            Ok(Ok(reply)) => exec_result(reply),
            _ => Status::Unknown,
        };
        Ok(Outcome { status })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fixed_inputs_and_strict_exec_results() {
        let good = json!({"dbIndex": 2, "key": " exact ", "initial": {"kind": "zset", "score": "1e-2", "member": ""}});
        assert!(serde_json::from_value::<Input>(good)
            .unwrap()
            .command()
            .is_ok());
        let bad = json!({"dbIndex": 2, "key": "k", "initial": {"kind": "zset", "score": "NaN", "member": "x"}});
        assert!(serde_json::from_value::<Input>(bad)
            .unwrap()
            .command()
            .is_err());
        let extra = json!({"dbIndex": 2, "key": "k", "initial": {"kind": "set", "member": "x", "command": "DEL"}});
        assert!(serde_json::from_value::<Input>(extra).is_err());
        assert_eq!(exec_result(Value::Nil), Status::Conflict);
        assert_eq!(
            exec_result(Value::Array(vec![Value::Int(1)])),
            Status::Created
        );
        assert_eq!(
            exec_result(Value::Array(vec![Value::Int(0)])),
            Status::Unknown
        );
    }
}
