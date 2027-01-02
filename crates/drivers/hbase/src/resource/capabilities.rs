pub const HBASE_PROVIDER_ID: &str = "hbase";

pub fn hbase_capability_evidence() -> Vec<(&'static str, String)> {
    vec![
        (
            "stateful_session",
            "declined: a resource is one reqwest::Client in HBaseDriver::clients \
             (src/hbase.rs:14); the Stargate REST API carries no session id and no session state \
             between requests, and GET / reports cluster status rather than a session"
                .to_string(),
        ),
        (
            "namespace_switch",
            "declined: the namespace is the base URL built from the connection config \
             (base_url, src/hbase.rs:259); a Stargate endpoint exposes no second namespace to \
             switch to, and get_tables rejects a schema argument outright (src/hbase.rs:286)"
                .to_string(),
        ),
        (
            "context_observation",
            "declined: there is no server-side session context to read back, so observe_session \
             reports SessionContext::unobserved() with ObservationConfidence::Unknown"
                .to_string(),
        ),
        (
            "transaction_observation",
            "declined: no transaction exists on this resource — see the transactions cell"
                .to_string(),
        ),
        (
            "session_scoped_handles",
            "declined: a scan opens a scanner, reads it to exhaustion and deletes it inside one \
             command (src/hbase.rs:55, HBaseDriver::scan), so the driver issues no cursor, scanner \
             or prepared-statement handle that outlives the call; execute_on_resource reports an \
             empty list rather than inventing one"
                .to_string(),
        ),
        (
            "reset_for_reuse",
            "declined: initialization_requirements is empty, so no baseline exists to replay; \
             reset_resource returns ResetDisposition::Discard and never claims Verified"
                .to_string(),
        ),
        (
            "precise_cancel",
            "declined: the driver keeps no execution registry, so no execution id can be addressed; \
             DatabaseDriver::cancel_query is a no-op Ok(()) (src/hbase.rs:498) and the contract \
             forbids using it as a fallback"
                .to_string(),
        ),
        (
            "snapshots",
            "declined: no snapshot endpoint is called anywhere in src/hbase.rs; Stargate offers \
             none, and HBase snapshots are a master-server concept this REST surface does not \
             expose"
                .to_string(),
        ),
        (
            "transactions",
            "declined: the Stargate REST API has no transaction endpoint and \
             HBaseDriver::execute refuses writes (src/hbase.rs:453), so isolation_levels is empty \
             rather than declaring a level nothing honours"
                .to_string(),
        ),
        (
            "ddl_atomicity",
            "declined: no DDL path exists on this provider — execute is refused before the wire — \
             so the map is empty and an absent key resolves to Unknown"
                .to_string(),
        ),
        (
            "data",
            "unknown: DataSupport has no 'buffered read-only' member. StreamingReadOnly would \
             over-claim incremental delivery, BufferedReadWrite would over-claim writes the driver \
             refuses, and Unsupported is a measured absence that would deny real row reads. Unknown \
             claims nothing and fails closed"
                .to_string(),
        ),
        (
            "backup",
            "unknown: this driver produces and consumes no artifact, and none of the 15 contract \
             methods carries a backup surface"
                .to_string(),
        ),
        (
            "namespace_shape",
            "confirmed: levels is empty because Stargate has no database, catalog or schema level; \
             NamespaceShape::canonicalize therefore *rejects* any value supplied for an undeclared \
             level instead of dropping it"
                .to_string(),
        ),
        (
            "connection_cost",
            "confirmed: one acquire creates exactly one reqwest::Client (src/hbase.rs:259, connect), \
             so PoolBounded{1} matches what the driver builds. The TCP socket level is *not* \
             declared: reqwest pools sockets internally and this driver exposes no bound over them"
                .to_string(),
        ),
        (
            "session_continuity",
            "confirmed: describe_resource declares SessionContinuity::Leased. One client is not a \
             fixed session — a pool of size one would pass for one, which is exactly the confusion \
             SessionContinuity::is_fixed() exists to prevent"
                .to_string(),
        ),
    ]
}
