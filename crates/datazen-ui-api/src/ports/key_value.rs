use super::*;

pub trait KeyValuePort {
    fn native_kv_console_commands(&self) -> native_kv::KvConsoleCommands {
        &[]
    }

    fn native_kv_all_search_supported(&self, _owner: &NativeKvStringSearchOwner) -> bool {
        false
    }

    desktop_fallback! {
        None;
        fn begin_native_kv_all_search(
            &mut self,
            _request: NativeKvAllSearchRequest,
        ) -> Option<std::sync::mpsc::Receiver<NativeKvAllSearchDelivery>>;
        fn begin_native_kv_string_search(
            &mut self,
            _request: NativeKvStringSearchRequest,
        ) -> Option<std::sync::mpsc::Receiver<NativeKvStringSearchDelivery>>;
        fn native_kv_lease_generation(
            &self,
            _connection_id: &str,
            _open_generation: u32,
        ) -> Option<u32>;
        fn native_kv_foreground_generation(&self, _connection_id: &str) -> Option<u32>;
    }
}
