use super::*;

impl datazen_ui_api::ports::ExtensionPort for LiveAdapter {
    fn supports_wapp_zip_review(&self) -> bool {
        cfg!(unix)
    }

    fn begin_wapp_zip_review(&mut self, epoch: u64, picked: std::path::PathBuf) -> bool {
        self.wapp_review
            .get_mut()
            .ok()
            .is_some_and(|w| w.begin(epoch, picked))
    }

    fn poll_wapp_zip_review(&mut self) -> Option<datazen_ui_api::WappReviewDelivery> {
        self.wapp_review.get_mut().ok()?.poll()
    }

    fn discard_wapp_review(&mut self, pick_token: &str) {
        if let Ok(worker) = self.wapp_review.get_mut() {
            worker.discard(pick_token);
        }
    }

    fn cancel_wapp_review(&mut self, epoch: u64) {
        if let Ok(worker) = self.wapp_review.get_mut() {
            worker.cancel(epoch);
        }
    }

    fn wapp_listing_is_read_only(&self) -> bool {
        !cfg!(unix)
    }

    fn supports_wapp_list(&self) -> bool {
        cfg!(unix)
    }

    fn supports_wapp_management(&self) -> bool {
        cfg!(unix)
    }

    fn supports_wapp_pages(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn begin_wapp_list(&mut self, generation: u32) -> bool {
        let data_dir = self.data_dir.clone();
        self.wapp_listing
            .get_mut()
            .ok()
            .is_some_and(|listing| listing.begin(generation, data_dir))
    }

    fn poll_wapp_list(&mut self) -> Option<datazen_ui_api::WappListDelivery> {
        self.wapp_listing.get_mut().ok()?.poll()
    }

    fn supports_native_theme_packs(&self) -> bool {
        cfg!(unix)
    }

    fn read_native_theme_pack(
        &self,
        pack_id: &str,
    ) -> Result<datazen_ui_api::NativeThemePack, String> {
        crate::wapp_listing::read_native_theme_pack(&self.data_dir, pack_id)
    }

    fn begin_wapp_action(
        &mut self,
        generation: u64,
        action: datazen_ui_api::NativeWappAction,
    ) -> bool {
        if !cfg!(unix) {
            return false;
        }
        let prepared = match &action {
            datazen_ui_api::NativeWappAction::Install { pick_token } => self
                .wapp_review
                .get_mut()
                .ok()
                .and_then(|worker| worker.take(pick_token)),
            _ => None,
        };
        if matches!(&action, datazen_ui_api::NativeWappAction::Install { .. }) && prepared.is_none()
        {
            return false;
        }
        self.wapp_action
            .get_mut()
            .ok()
            .is_some_and(|worker| worker.begin(generation, self.data_dir.clone(), action, prepared))
    }

    fn poll_wapp_action(&mut self) -> Option<datazen_ui_api::NativeWappActionDelivery> {
        self.wapp_action.get_mut().ok()?.poll()
    }
}
