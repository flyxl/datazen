use super::*;

pub trait ExtensionPort {
    desktop_fallback! {
        false;
        fn supports_wapp_zip_review(&self) -> bool;
        fn begin_wapp_zip_review(&mut self, _epoch: u64, _picked: std::path::PathBuf) -> bool;
        fn wapp_listing_is_read_only(&self) -> bool;
        fn supports_wapp_management(&self) -> bool;
        fn supports_wapp_pages(&self) -> bool;
        fn supports_native_theme_packs(&self) -> bool;
        fn begin_wapp_list(&mut self, _generation: u32) -> bool;
        fn begin_wapp_action(&mut self, _generation: u64, _action: NativeWappAction) -> bool;
    }

    desktop_fallback! {
        None;
        fn poll_wapp_zip_review(&mut self) -> Option<WappReviewDelivery>;
        fn poll_wapp_list(&mut self) -> Option<WappListDelivery>;
        fn poll_wapp_action(&mut self) -> Option<NativeWappActionDelivery>;
    }

    fn discard_wapp_review(&mut self, _pick_token: &str) {}

    fn cancel_wapp_review(&mut self, _epoch: u64) {}

    fn supports_wapp_list(&self) -> bool {
        self.wapp_listing_is_read_only()
    }

    fn read_native_theme_pack(&self, _pack_id: &str) -> Result<NativeThemePack, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn execute_driver_command(
        &mut self,
        _driver_type: &str,
        _command: &str,
        _input: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        Err(DESKTOP_NOT_IMPLEMENTED.to_string())
    }
}
