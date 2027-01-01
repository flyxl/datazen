//! Workflow-only formatter backend. No UI/adapter wiring or Query session.
//! Drive admission and delivery on a host worker, with the current cached
//! formatter preferences. The caller owns visual draft/step identity.

use datazen::execution::runtime::driver_registry::DriverRegistry;
use datazen_driver_api::DriverCategory;
use datazen_ui_api::{
    native_sql_format::{
        engine_options_for, trim_like_react, NativeSqlFormatError as Error,
        NativeSqlFormatLanguage, NATIVE_SQL_FORMAT_MAX_INPUT_BYTES,
    },
    SqlFormatOptions, SqlFormatRequest,
};

use super::{supports_language, worker::FormatterWorker};
use crate::FileConnectionRepository;

pub use datazen_ui_api::native_sql_format::{
    WorkflowFormatDelivery, WorkflowFormatGeneration, WorkflowFormatRequest,
};

#[derive(PartialEq, Eq)]
struct Admission {
    configured_driver: String,
    registered_driver: String,
    registered_family: String,
    options: SqlFormatRequest,
}

async fn admission(
    repository: &FileConnectionRepository,
    registry: &DriverRegistry,
    profile: &str,
    preferences: &SqlFormatOptions,
) -> Result<Admission, Error> {
    let configured_driver = repository
        .saved_driver_kind(&crate::host_connection_scope(), profile)
        .map_err(|_| Error::Rejected)?
        .ok_or(Error::Rejected)?;
    let driver = registry
        .get(&configured_driver)
        .await
        .ok_or(Error::Unavailable)?;
    if driver.driver_category() != DriverCategory::Sql {
        return Err(Error::Rejected);
    }
    let registered_driver = driver.driver_type();
    let registered_family = driver.sync_family();
    let language =
        NativeSqlFormatLanguage::for_driver(&registered_driver, Some(&registered_family));
    if language == NativeSqlFormatLanguage::Sql || !supports_language(language) {
        return Err(Error::Rejected);
    }
    Ok(Admission {
        configured_driver,
        registered_driver,
        registered_family,
        options: engine_options_for(language, preferences),
    })
}

struct Accepted {
    generation: WorkflowFormatGeneration,
    saved_profile_id: String,
    admission: Admission,
}

/// Capacity one, never shared with the Query formatter. No document text is
/// handed to the driver. A future visual caller must recheck its own draft,
/// step, document bytes and selection before applying any delivery.
pub struct WorkflowFormatter {
    worker: FormatterWorker,
    accepted: Option<Accepted>,
}

impl WorkflowFormatter {
    pub fn launch() -> Result<Self, Error> {
        Ok(Self {
            worker: FormatterWorker::launch().map_err(|_| Error::Unavailable)?,
            accepted: None,
        })
    }

    pub async fn begin(
        &mut self,
        repository: &FileConnectionRepository,
        registry: &DriverRegistry,
        preferences: &SqlFormatOptions,
        request: WorkflowFormatRequest,
    ) -> Result<(), Error> {
        if request.sql.len() > NATIVE_SQL_FORMAT_MAX_INPUT_BYTES {
            return Err(Error::Limit);
        }
        if request.sql.is_empty()
            || request.sql.contains('\r')
            || trim_like_react(&request.sql).len() != request.sql.len()
        {
            return Err(Error::Rejected);
        }
        let admitted =
            admission(repository, registry, &request.saved_profile_id, preferences).await?;
        self.worker
            .submit(request.generation.0, request.sql, admitted.options.clone())?;
        self.accepted = Some(Accepted {
            generation: request.generation,
            saved_profile_id: request.saved_profile_id,
            admission: admitted,
        });
        Ok(())
    }

    pub async fn poll(
        &mut self,
        repository: &FileConnectionRepository,
        registry: &DriverRegistry,
        preferences: &SqlFormatOptions,
        expected: WorkflowFormatGeneration,
    ) -> Option<WorkflowFormatDelivery> {
        let pending = self
            .accepted
            .as_ref()
            .filter(|job| job.generation == expected)?;
        let done = self
            .worker
            .poll()
            .filter(|result| result.generation == expected.0)?;
        let admitted =
            admission(repository, registry, &pending.saved_profile_id, preferences).await;
        let result = if admitted.as_ref().ok() == Some(&pending.admission) {
            done.result
        } else {
            Err(Error::Cancelled)
        };
        self.accepted = None;
        Some(WorkflowFormatDelivery {
            generation: expected,
            result,
        })
    }

    pub fn cancel(&mut self, expected: WorkflowFormatGeneration) {
        if self
            .accepted
            .as_ref()
            .is_some_and(|job| job.generation == expected)
        {
            self.worker.cancel(expected.0);
            self.accepted = None;
        }
    }
}

#[cfg(test)]
mod tests;
