use super::*;

pub trait KeyValuePort {
    fn native_kv_console_commands(&self) -> native_kv::KvConsoleCommands {
        &[]
    }

    /// Whether this standalone attachment can use the existing Redis scan
    /// commands in All mode. This does not admit or reserve a request.
    fn native_kv_all_search_supported(&self, _owner: &NativeKvStringSearchOwner) -> bool {
        false
    }

    desktop_fallback! {
        None;
        fn begin_native_kv_all_search(
            &mut self,
            _request: NativeKvAllSearchRequest,
        ) -> Option<std::sync::mpsc::Receiver<NativeKvAllSearchDelivery>>;
        /// Optional native Redis left-rail String search. The owner is published by
        /// the live pane controller, never by a rendering or background callback.
        fn begin_native_kv_string_search(
            &mut self,
            _request: NativeKvStringSearchRequest,
        ) -> Option<std::sync::mpsc::Receiver<NativeKvStringSearchDelivery>>;
        /// Report a saved Redis lease only for this accepted foreground open.
        fn native_kv_lease_generation(
            &self,
            _connection_id: &str,
            _open_generation: u32,
        ) -> Option<u32>;
        /// Actual foreground saved Redis lease, regardless of the latest open result.
        fn native_kv_foreground_generation(&self, _connection_id: &str) -> Option<u32>;
    }
}
