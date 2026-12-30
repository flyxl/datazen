use super::*;

impl datazen_ui_api::ports::TablePort for LiveAdapter {
    fn supports_native_table_toolbar(&self) -> bool {
        true
    }

    fn begin_native_table_ai_filter(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
        prompt: String,
        language: datazen_ui_api::BuiltinLanguage,
    ) -> Option<std::sync::mpsc::Receiver<Result<Vec<datazen_ui_api::FilterCondition>, String>>>
    {
        table_toolbar::smart_filter(
            self.session.clone(),
            self.data_dir.clone(),
            self.ai_profiles.clone(),
            target,
            prompt,
            language,
        )
    }

    fn begin_native_named_views(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
        request: datazen_ui_api::native_table_toolbar::NamedViewRequest,
    ) -> Option<
        std::sync::mpsc::Receiver<
            Result<datazen_ui_api::native_table_toolbar::NamedViewReply, String>,
        >,
    > {
        table_toolbar::named_views(self.session.clone(), self.data_dir.clone(), target, request)
    }

    fn supports_native_column_stats(&self, target: &datazen_ui_api::NativeStructureTarget) -> bool {
        self.session
            .lock()
            .is_ok_and(|session| column_stats::available(target, &session))
    }

    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn native_table_time_display_context(&self) -> Option<time_display_dto::Context> {
        self.time_display.context(&self.session)
    }

    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn begin_native_table_time_display(&mut self, request: time_display_dto::Candidate) -> bool {
        let Ok(jobs) = self.jobs.get_mut() else {
            return false;
        };
        self.time_display.begin(&self.session, request, |request| {
            jobs.send(HostJob::ReadRetainedTableTimeDisplay(request))
                .is_ok()
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn accept_native_table_time_display(&mut self, ack: time_display_dto::Ack) -> bool {
        let Ok(jobs) = self.jobs.get_mut() else {
            return false;
        };
        self.time_display.accept(&self.session, ack, |ack| {
            jobs.send(HostJob::AcceptRetainedTableTimeDisplay(ack))
                .is_ok()
        })
    }

    #[cfg(all(target_os = "linux", feature = "native-retained-table-time-display"))]
    fn retire_native_table_time_display(&mut self, request: &time_display_dto::Candidate) {
        self.time_display.retire(request);
    }

    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<TablePage, String> {
        // N4 wires the read through the session; until then the fixed
        // error keeps the port's fallback honest.
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn supports_native_cell_preview(&self) -> bool {
        true
    }

    fn supports_native_table_transactions(&self) -> bool {
        true
    }

    fn take_native_foreign_key_actions(
        &mut self,
        request: &datazen_ui_api::NativeForeignKeyActionsRequest,
    ) -> Option<Vec<datazen_ui_api::NativeForeignKeyActions>> {
        let (issued, actions) = self
            .structure_fk_sidecars
            .remove(&(request.generation, request.target.table.clone()))??;
        (issued == *request).then_some(actions)
    }

    fn supports_native_binary_cell_write(&self) -> bool {
        self.session.lock().ok().is_some_and(|session| {
            session
                .driver
                .as_ref()
                .is_some_and(|driver| driver.supports_binary_resource_writes())
        })
    }

    fn read_native_binary_cell_file(&self, path: &std::path::Path) -> Result<Vec<u8>, String> {
        binary_cell_file::read(path)
    }
}
