//! Bounded Workflow-only mailbox. Repository admission and revalidation run
//! off the UI thread, and this port has no access to a Query/session/job runner.
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use crossbeam_queue::ArrayQueue;
use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen_ui_api::native_sql_format::{
    options_from_settings, NativeSqlFormatError as Error, WorkflowFormatDelivery,
    WorkflowFormatGeneration, WorkflowFormatRequest, NATIVE_SQL_FORMAT_MAX_INPUT_BYTES,
};

use super::workflow::WorkflowFormatter;
use crate::FileConnectionRepository;

struct Mailbox {
    current: AtomicU64,
    closed: AtomicBool,
    pending: ArrayQueue<(u64, WorkflowFormatRequest)>,
    ready: ArrayQueue<(u64, WorkflowFormatDelivery)>,
}

pub(crate) struct WorkflowFormatPort {
    mailbox: Arc<Mailbox>,
    thread: JoinHandle<()>,
    serial: u64,
    active: Option<(u64, WorkflowFormatGeneration)>,
}

impl WorkflowFormatPort {
    pub(crate) fn launch(
        repository: Arc<FileConnectionRepository>,
        registry: Arc<DriverRegistry>,
        settings: Arc<Mutex<serde_json::Value>>,
    ) -> Option<Self> {
        let formatter = WorkflowFormatter::launch().ok()?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        let mailbox = Arc::new(Mailbox {
            current: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            pending: ArrayQueue::new(1),
            ready: ArrayQueue::new(1),
        });
        let worker_mailbox = Arc::clone(&mailbox);
        let thread = thread::Builder::new()
            .name("datazen-workflow-format".into())
            .spawn(move || {
                run(
                    worker_mailbox,
                    formatter,
                    runtime,
                    repository,
                    registry,
                    settings,
                )
            })
            .ok()?;
        Some(Self {
            mailbox,
            thread,
            serial: 0,
            active: None,
        })
    }

    pub(crate) fn begin(&mut self, request: WorkflowFormatRequest) -> Result<(), Error> {
        if request.sql.len() > NATIVE_SQL_FORMAT_MAX_INPUT_BYTES
            || request.saved_profile_id.len() > 1024
        {
            return Err(Error::Limit);
        }
        if request.saved_profile_id.is_empty() {
            return Err(Error::Rejected);
        }
        if self.thread.is_finished() {
            return Err(Error::Unavailable);
        }
        self.serial = self.serial.checked_add(1).ok_or(Error::Unavailable)?;
        self.active = Some((self.serial, request.generation));
        self.mailbox.current.store(self.serial, Ordering::Release);
        let _ = self.mailbox.pending.force_push((self.serial, request));
        self.thread.thread().unpark();
        Ok(())
    }

    pub(crate) fn poll(
        &mut self,
        expected: WorkflowFormatGeneration,
    ) -> Option<WorkflowFormatDelivery> {
        let (serial, generation) = self
            .active
            .filter(|(_, generation)| *generation == expected)?;
        while let Some((finished, delivery)) = self.mailbox.ready.pop() {
            if serial == finished && generation == delivery.generation {
                self.active = None;
                return Some(delivery);
            }
        }
        if self.thread.is_finished() {
            self.active = None;
            return Some(WorkflowFormatDelivery {
                generation,
                result: Err(Error::Unavailable),
            });
        }
        None
    }

    pub(crate) fn cancel(&mut self, expected: WorkflowFormatGeneration) {
        if self
            .active
            .is_some_and(|(_, generation)| generation == expected)
        {
            self.active = None;
            self.mailbox.current.store(0, Ordering::Release);
            let _ = self.mailbox.pending.pop();
            self.thread.thread().unpark();
        }
    }
}

impl Drop for WorkflowFormatPort {
    fn drop(&mut self) {
        self.mailbox.closed.store(true, Ordering::Release);
        self.mailbox.current.store(0, Ordering::Release);
        self.thread.thread().unpark();
    }
}

fn run(
    mailbox: Arc<Mailbox>,
    mut formatter: WorkflowFormatter,
    runtime: tokio::runtime::Runtime,
    repository: Arc<FileConnectionRepository>,
    registry: Arc<DriverRegistry>,
    settings: Arc<Mutex<serde_json::Value>>,
) {
    let preferences = || {
        settings
            .lock()
            .ok()
            .and_then(|document| options_from_settings(&document))
    };
    let owns = |serial| {
        !mailbox.closed.load(Ordering::Acquire) && mailbox.current.load(Ordering::Acquire) == serial
    };
    while !mailbox.closed.load(Ordering::Acquire) {
        let Some((serial, request)) = mailbox.pending.pop() else {
            thread::park();
            continue;
        };
        if !owns(serial) {
            continue;
        }
        let generation = request.generation;
        let result = match preferences() {
            Some(pref) => runtime.block_on(formatter.begin(&repository, &registry, &pref, request)),
            None => Err(Error::Rejected),
        };
        if let Err(error) = result {
            if owns(serial) {
                let _ = mailbox.ready.force_push((
                    serial,
                    WorkflowFormatDelivery {
                        generation,
                        result: Err(error),
                    },
                ));
            }
            continue;
        }
        while owns(serial) {
            let Some(pref) = preferences() else {
                formatter.cancel(generation);
                if owns(serial) {
                    let _ = mailbox.ready.force_push((
                        serial,
                        WorkflowFormatDelivery {
                            generation,
                            result: Err(Error::Cancelled),
                        },
                    ));
                }
                break;
            };
            if let Some(mut delivery) =
                runtime.block_on(formatter.poll(&repository, &registry, &pref, generation))
            {
                // Do not publish options that changed while the file metadata
                // was being revalidated off-thread.
                if preferences().as_ref() != Some(&pref) {
                    delivery.result = Err(Error::Cancelled);
                }
                if owns(serial) {
                    let _ = mailbox.ready.force_push((serial, delivery));
                }
                break;
            }
            thread::park_timeout(Duration::from_millis(4));
        }
        formatter.cancel(generation);
    }
}

#[cfg(test)]
mod tests;
