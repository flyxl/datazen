//! Bind the shared durable jobs repository to the Desktop AppDb.

use std::sync::Arc;

use super::AppDb;
use datazen::jobs::JobClock;

pub use datazen_local_jobs::SqliteJobRepository;

pub fn repository(
    db: Arc<AppDb>,
    clock: Arc<dyn JobClock>,
    claim_ttl_secs: i64,
) -> SqliteJobRepository {
    SqliteJobRepository::new(Arc::clone(&db.conn), clock, claim_ttl_secs)
}
