use super::*;

impl datazen_ui_api::ports::KeyValuePort for LiveAdapter {
    fn native_kv_lease_generation(&self, id: &str, open_generation: u32) -> Option<u32> {
        retained_kv::lease(&self.session, id, Some(open_generation))
    }

    fn native_kv_foreground_generation(&self, connection_id: &str) -> Option<u32> {
        retained_kv::lease(&self.session, connection_id, None)
    }

    fn native_kv_console_commands(&self) -> datazen_ui_api::native_kv::KvConsoleCommands {
        datazen_driver_bundle::key_value::console::COMMANDS
    }

    fn native_kv_all_search_supported(
        &self,
        owner: &datazen_ui_api::NativeKvStringSearchOwner,
    ) -> bool {
        native_kv_string_search::all_supported(&self.session, owner)
    }

    fn begin_native_kv_all_search(
        &mut self,
        request: datazen_ui_api::NativeKvAllSearchRequest,
    ) -> Option<std::sync::mpsc::Receiver<datazen_ui_api::NativeKvAllSearchDelivery>> {
        use datazen_ui_api::NativeKvAllSearchDelivery as Delivery;
        let (reply, receiver) = std::sync::mpsc::channel();
        match native_kv_string_search::admit_all_current(&self.session, &request) {
            Ok((activation, work)) => {
                let _ = self.jobs.lock().ok()?.send(HostJob::NativeKvAllSearch {
                    activation,
                    request,
                    work,
                    reply,
                });
            }
            Err(error) => {
                let _ = reply.send(Delivery {
                    request,
                    result: Err(error),
                });
            }
        }
        Some(receiver)
    }

    fn begin_native_kv_string_search(
        &mut self,
        request: datazen_ui_api::NativeKvStringSearchRequest,
    ) -> Option<std::sync::mpsc::Receiver<datazen_ui_api::NativeKvStringSearchDelivery>> {
        use datazen_ui_api::NativeKvStringSearchDelivery as Delivery;
        use native_kv_string_search::Admission;
        let (reply, receiver) = std::sync::mpsc::channel();
        match native_kv_string_search::admit_current(&self.session, &request) {
            Ok((_, Admission::Ready(response))) => {
                let _ = reply.send(Delivery {
                    request,
                    result: Ok(response),
                });
            }
            Err(error) => {
                let _ = reply.send(Delivery {
                    request,
                    result: Err(error),
                });
            }
            Ok((activation, Admission::Work(work))) => {
                // If a dead worker drops the reply, the caller treats disconnect
                // as unavailable. Its reserved slot cannot be reused in this adapter.
                let _ = self.jobs.lock().ok()?.send(HostJob::NativeKvStringSearch {
                    activation,
                    request,
                    work,
                    reply,
                });
            }
        }
        Some(receiver)
    }
}
