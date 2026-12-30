//! Queue SQL operations with the session identity observed at enqueue time.
use super::{HostJob, LiveAdapter, LiveSession, QueuedSqlAdmission};
use datazen_driver_api::{DatabaseDriver, DriverCategory};
use datazen_ui_api::NativeQueryToolTarget;
use std::sync::{mpsc, Arc, Mutex};

pub(super) const STRUCTURE_UNAVAILABLE: &str = "The structure worker is unavailable.";

impl LiveAdapter {
    pub(super) fn enqueue_sql<T>(
        &self,
        unavailable: &'static str,
        job: impl FnOnce(QueuedSqlAdmission, mpsc::Sender<T>) -> HostJob,
    ) -> Result<mpsc::Receiver<T>, String> {
        let (reply, receiver) = mpsc::channel();
        let jobs = self.jobs.lock().map_err(|_| unavailable)?;
        jobs.send(job(QueuedSqlAdmission::capture(&self.session), reply))
            .map_err(|_| unavailable)?;
        Ok(receiver)
    }
}

/// Only the SQL worker polls these futures. The channel carries a single-use
/// operation, not the future itself, so it cannot start on the UI thread.
pub(super) enum Worker<'a> {
    Ready(&'a tokio::runtime::Runtime, &'a Arc<Mutex<LiveSession>>),
    Unavailable,
}

pub(super) type Command = Box<dyn FnOnce(Worker<'_>) + Send>;

fn command<T: Send + 'static>(
    admission: QueuedSqlAdmission,
    reply: mpsc::Sender<Result<T, String>>,
    unavailable: &'static str,
    operation: impl AsyncFnOnce(&Arc<Mutex<LiveSession>>, &QueuedSqlAdmission) -> Result<T, String>
        + Send
        + 'static,
) -> Command {
    Box::new(move |worker| {
        let result = match worker {
            Worker::Ready(runtime, live) => runtime.block_on(operation(live, &admission)),
            Worker::Unavailable => Err(unavailable.to_owned()),
        };
        let _ = reply.send(result);
    })
}

impl LiveAdapter {
    pub(super) fn enqueue_command<T: Send + 'static>(
        &self,
        unavailable: &'static str,
        operation: impl AsyncFnOnce(&Arc<Mutex<LiveSession>>, &QueuedSqlAdmission) -> Result<T, String>
            + Send
            + 'static,
    ) -> Result<mpsc::Receiver<Result<T, String>>, String> {
        self.enqueue_sql(unavailable, |admission, reply| {
            HostJob::SqlCommand(command(admission, reply, unavailable, operation))
        })
    }
}

pub(super) const READ_ONLY: &str = "This connection is read-only.";

pub(super) enum Access {
    Close,
    Write,
}

/// Each menu action has its own messages, but uses the same session checks.
/// The caller keeps the session locked until it has copied the matching handle.
pub(super) struct SqlAction {
    pub unavailable: &'static str,
    pub changed: &'static str,
}

impl SqlAction {
    pub(super) fn driver<'a>(
        &self,
        session: &'a LiveSession,
        admission: Option<&QueuedSqlAdmission>,
    ) -> Result<&'a Arc<dyn DatabaseDriver>, &'static str> {
        if admission.is_some_and(|owner| !owner.matches_session(session)) {
            return Err(self.changed);
        }
        let driver = session.driver.as_ref().ok_or(self.unavailable)?;
        if session.kv_epoch.is_some() || driver.driver_category() != DriverCategory::Sql {
            return Err(self.unavailable);
        }
        Ok(driver)
    }

    pub(super) fn query_tool_driver<'a>(
        &self,
        session: &'a LiveSession,
        admission: Option<&QueuedSqlAdmission>,
        target: &NativeQueryToolTarget,
        database: Option<&str>,
        access: Access,
    ) -> Result<&'a Arc<dyn DatabaseDriver>, &'static str> {
        let driver = self.driver(session, admission)?;
        if matches!(access, Access::Write) && (session.read_only || target.connection_read_only) {
            return Err(READ_ONLY);
        }
        if !session.is_open()
            || session.generation != target.live_generation
            || session.connection.as_deref() != Some(&target.current.connection_id)
            || session.database.as_deref() != Some(&target.current.database)
            || database.is_some_and(|name| {
                name.trim().is_empty()
                    || !session
                        .dashboard_databases
                        .iter()
                        .any(|known| known == name)
            })
            || !driver.driver_type().eq_ignore_ascii_case(&target.engine)
        {
            return Err(self.changed);
        }
        Ok(driver)
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;

    #[test]
    fn failed_worker_replies_once_without_starting_the_command() {
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let task = command(
            QueuedSqlAdmission::Legacy,
            tx,
            "unavailable",
            async |_, _| panic!("an unavailable worker must not run SQL"),
        );
        task(Worker::Unavailable);
        assert_eq!(rx.recv(), Ok(Err("unavailable".to_owned())));
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }

    #[test]
    fn execution_observes_the_original_admission_and_current_worker_session() {
        let live = Arc::new(Mutex::new(LiveSession::default()));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let (tx, rx) = mpsc::channel();
        let task = command(
            QueuedSqlAdmission::Unavailable,
            tx,
            "unavailable",
            async |live, owner| {
                assert!(matches!(owner, QueuedSqlAdmission::Unavailable));
                Ok(live.lock().unwrap().generation)
            },
        );
        live.lock().unwrap().generation = 9;
        task(Worker::Ready(&runtime, &live));
        assert_eq!(rx.recv(), Ok(Ok(9)));
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
}
