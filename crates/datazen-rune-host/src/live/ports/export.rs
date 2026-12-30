use super::*;

impl datazen_ui_api::ports::ExportPort for LiveAdapter {
    fn supports_native_grid_export(&self) -> bool {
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
        let connection = {
            let session = self.session.lock().expect("the live session lock");
            if !session.is_open() {
                return Err("the live session is not open".into());
            }
            session.connection.clone().unwrap_or_default()
        };
        let config = self.plain_config(&connection)?;
        Ok(self.host_jobs.spawn_export(
            Arc::clone(&self.registry),
            config,
            table.to_owned(),
            format.to_owned(),
            range.to_owned(),
            self.data_dir.join("exports"),
            path.map(std::path::PathBuf::from),
        ))
    }
}
