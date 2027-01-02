use super::*;

impl datazen_ui_api::ports::ExportPort for LiveAdapter {
    fn supports_verified_sql_update_export(&self) -> bool {
        self.session.lock().ok().is_some_and(|session| {
            session
                .driver
                .as_ref()
                .is_some_and(|driver| driver.supports_verified_table_reads())
        })
    }

    #[cfg(unix)]
    fn supports_committed_snapshot_table_export(
        &self,
        target: &datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        let Some((repository, attachment)) = self.rename_repository.as_ref().zip(
            navigator_batch_export::committed_target_attachment(&self.session, target),
        ) else {
            return false;
        };
        repository
            .with_locked_export_profile(
                &crate::host_connection_scope(),
                &target.connection,
                |config| attachment.matches(&config),
            )
            .ok()
            .flatten()
            == Some(true)
    }

    #[cfg(unix)]
    fn begin_committed_native_table_export(
        &mut self,
        request: datazen_ui_api::native_batch_export::Request,
    ) -> Result<datazen_ui_api::native_batch_export::Job, String> {
        if self.rename_repository.is_none() {
            return Err(
                "Committed persistent table export requires a reviewed saved connection.".into(),
            );
        }
        navigator_batch_export::committed_destination(&self.session, &request.spec)?;
        navigator_batch_export::destination(&self.session, &request.spec)?;
        let (work, job) = navigator_batch_export::Work::new_committed(request);
        self.jobs
            .get_mut()
            .map_err(|_| navigator_batch_export::UNAVAILABLE.to_owned())?
            .send(HostJob::NavigatorBatchExport(work))
            .map_err(|_| navigator_batch_export::UNAVAILABLE.to_owned())?;
        Ok(job)
    }

    fn supports_native_grid_export(&self) -> bool {
        true
    }

    fn supports_settings_table_export(&self) -> bool {
        true
    }

    fn begin_native_grid_export(
        &mut self,
        request: datazen_ui_api::native_grid_export::Request,
    ) -> Result<datazen_ui_api::native_batch_export::Job, String> {
        #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
        let owner = request.page.clone();
        let (work, job) = grid_export::Work::new(request);
        self.jobs
            .get_mut()
            .map_err(|_| grid_export::UNAVAILABLE.to_owned())?
            .send(HostJob::GridExport {
                work,
                #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
                owner,
            })
            .map_err(|_| grid_export::UNAVAILABLE.to_owned())?;
        Ok(job)
    }

    fn native_batch_export_destination(
        &self,
        spec: &datazen_ui_api::native_batch_export::Spec,
    ) -> Result<datazen_ui_api::native_batch_export::Destination, String> {
        navigator_batch_export::destination(&self.session, spec)
    }

    fn begin_native_batch_export(
        &mut self,
        request: datazen_ui_api::native_batch_export::Request,
    ) -> Result<datazen_ui_api::native_batch_export::Job, String> {
        navigator_batch_export::destination(&self.session, &request.spec)?;
        let (work, job) = navigator_batch_export::Work::new(request);
        self.jobs
            .get_mut()
            .map_err(|_| navigator_batch_export::UNAVAILABLE.to_owned())?
            .send(HostJob::NavigatorBatchExport(work))
            .map_err(|_| navigator_batch_export::UNAVAILABLE.to_owned())?;
        Ok(job)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn begin_owned_binary_file_save(
        &mut self,
        destination: std::path::PathBuf,
        bytes: Vec<u8>,
    ) -> Result<std::sync::mpsc::Receiver<datazen_ui_api::NativeBinaryFileSaveOutcome>, String>
    {
        crate::binary_file_save::start(destination, bytes)
            .map_err(|_| "Could not start saving the selected value.".to_owned())
    }

    fn supports_owned_binary_file_save(&self) -> bool {
        cfg!(any(target_os = "linux", target_os = "macos"))
    }

    fn start_export(
        &mut self,
        table: &str,
        format: &str,
        range: &str,
        path: Option<&str>,
    ) -> Result<u64, String> {
        self.start_settings_table_export(table, format, range, path)
    }
}
