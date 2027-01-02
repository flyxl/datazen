
use crate::i18n::t;
use crate::state_def::AppState;
use crate::types::Section;
use crate::views::{InstallWappStep, WappPackageKind, WappRemoveRequest};
use datazen_ui_api::types::wapp::WappSummary;
use datazen_ui_api::{
    NativeWappAction, NativeWappActionDelivery, NativeWappActionError, NativeWappActionOutcome,
    WappListDelivery, WappListError,
};
use rune::{FileDialogOptions, FileDialogResult, Tx};

impl AppState {
    pub fn open_install_wapp_dialog(&mut self) {
        self.install_wapp_open = true;
        self.install_wapp_epoch = self.install_wapp_epoch.wrapping_add(1);
        self.reset_install_wapp_flow();
    }

    pub fn close_install_wapp_dialog(&mut self) {
        if self.install_wapp_installing {
            return;
        }
        self.desktop.cancel_wapp_review(self.install_wapp_epoch);
        if let Some(preview) = &self.install_wapp_preview {
            self.desktop.discard_wapp_review(&preview.pick_token);
        }
        self.install_wapp_open = false;
        self.reset_install_wapp_flow();
    }

    pub fn back_to_install_wapp_select(&mut self) {
        self.desktop.cancel_wapp_review(self.install_wapp_epoch);
        if let Some(preview) = &self.install_wapp_preview {
            self.desktop.discard_wapp_review(&preview.pick_token);
        }
        self.install_wapp_step = InstallWappStep::Select;
        self.install_wapp_preview = None;
        self.install_wapp_error = None;
    }

    pub fn begin_install_wapp_pick(&mut self, kind: WappPackageKind, tx: &mut Tx) {
        if self.install_wapp_inspecting
            || self.install_wapp_installing
            || (self.desktop.wapp_listing_is_read_only()
                && !self.desktop.supports_wapp_zip_review())
        {
            return;
        }
        self.install_wapp_inspecting = true;
        self.install_wapp_error = None;
        let options = FileDialogOptions {
            title: match kind {
                WappPackageKind::Zip => t("extensions.install.browseZip").to_owned(),
                WappPackageKind::Folder => t("extensions.install.browseFolder").to_owned(),
            },
            ..Default::default()
        };
        let options = match kind {
            WappPackageKind::Zip => options.filter("Wapp package", &["zip"]),
            WappPackageKind::Folder => options,
        };
        let epoch = self.install_wapp_epoch;
        let answer = move |state: &mut AppState, result: FileDialogResult, _: &mut Tx| {
            if state.install_wapp_open && state.install_wapp_epoch == epoch {
                state.answer_install_wapp_pick(result);
            }
        };
        match kind {
            WappPackageKind::Zip => tx.open_file(options, answer),
            WappPackageKind::Folder => tx.open_folder(options, answer),
        }
    }

    pub fn answer_install_wapp_pick(&mut self, result: FileDialogResult) {
        self.install_wapp_inspecting = false;
        match result {
            Ok(None) => {}
            Ok(Some(path)) if self.desktop.supports_wapp_zip_review() => {
                if self
                    .desktop
                    .begin_wapp_zip_review(self.install_wapp_epoch, path.into())
                {
                    self.install_wapp_inspecting = true;
                } else {
                    self.install_wapp_inspect_failed(
                        t("extensions.native.reviewFailed").to_owned(),
                    );
                }
            }
            Ok(Some(_path)) => {
                self.install_wapp_inspect_failed(
                    "wapp package inspection needs the live host; the wapps install use cases are not wired into this Rune build yet"
                        .into(),
                );
            }
            Err(error) => {
                self.install_wapp_inspect_failed(format!(
                    "the package picker is unavailable ({error}); the install needs a package"
                ));
            }
        }
    }

    pub(crate) fn deliver_wapp_review(
        &mut self,
        answer: datazen_ui_api::WappReviewDelivery,
        tx: &mut Tx,
    ) -> bool {
        if !self.install_wapp_open
            || !self.install_wapp_inspecting
            || self.install_wapp_epoch != answer.epoch
        {
            if let Some(preview) = answer.preview {
                self.desktop.discard_wapp_review(&preview.pick_token);
            }
            return false;
        }
        self.install_wapp_inspecting = false;
        match answer.preview {
            Some(preview) => self.install_wapp_inspected(preview),
            None => {
                self.install_wapp_inspect_failed(t("extensions.native.reviewFailed").to_owned())
            }
        }
        if self.install_wapp_step == InstallWappStep::Review {
            tx.focus("extension-install-back", true);
        } else if self.install_wapp_error.is_some() {
            tx.focus("extension-install-browse-zip", true);
        }
        true
    }

    pub fn install_wapp_inspect_failed(&mut self, error: String) {
        self.install_wapp_preview = None;
        self.install_wapp_error = Some(error);
    }

    pub fn install_wapp_inspected(&mut self, preview: datazen_ui_api::ReviewedWapp) {
        self.install_wapp_preview = Some(preview);
        self.install_wapp_step = InstallWappStep::Review;
    }

    pub fn confirm_install_wapp(&mut self) {
        let Some(pick_token) = self
            .install_wapp_preview
            .as_ref()
            .map(|preview| preview.pick_token.clone())
            .filter(|token| !token.is_empty())
        else {
            return;
        };
        if self.install_wapp_installing || self.wapp_action_pending.is_some() {
            return;
        }
        self.install_wapp_installing = true;
        self.install_wapp_error = None;
        if !self.begin_wapp_action(NativeWappAction::Install { pick_token }) {
            self.install_wapp_installing = false;
            self.back_to_install_wapp_select();
            self.install_wapp_error = Some(t("extensions.native.actionFailed").to_owned());
        }
    }

    pub fn install_wapp_succeeded(&mut self) {
        self.install_wapp_installing = false;
        self.close_install_wapp_dialog();
        self.fetch_wapps();
    }


    pub fn fetch_wapps(&mut self) {
        if !self.desktop.supports_wapp_list() {
            self.wapps_loaded = true;
            self.wapps_error =
                Some("The installed Wapp registry is unavailable on this host.".into());
            return;
        }
        if self.wapps_pending.is_some() {
            return;
        }
        self.wapps_generation = self.wapps_generation.wrapping_add(1);
        let generation = self.wapps_generation;
        if self.desktop.begin_wapp_list(generation) {
            self.wapps_pending = Some(generation);
        } else {
            self.wapps_loaded = true;
            self.wapps_list_problem = Some(WappListError::Unavailable);
        }
    }

    pub(crate) fn deliver_wapp_list(&mut self, delivery: WappListDelivery) -> bool {
        if self.wapps_pending != Some(delivery.generation) {
            return false;
        }
        self.wapps_pending = None;
        self.wapps_loaded = true;
        match delivery.result {
            Ok(wapps) => self.wapps_loaded(wapps),
            Err(problem) => self.wapps_list_problem = Some(problem),
        }
        self.sync_native_theme_pack();
        true
    }

    pub fn wapps_loaded(&mut self, wapps: Vec<WappSummary>) {
        self.wapps = wapps;
        self.wapps_loaded = true;
        self.wapps_snapshot_known = true;
        self.wapps_error = None;
        self.wapps_list_problem = None;
    }

    pub fn toggle_wapp(&mut self, wapp_id: &str) {
        self.wapp_action_error = None;
        let was_enabled = self
            .wapps
            .iter()
            .any(|wapp| wapp.id == wapp_id && wapp.enabled);
        if let Err(message) = self.set_wapp_enabled(wapp_id, !was_enabled) {
            self.wapp_action_error = Some(message);
        }
    }

    pub fn set_wapp_enabled(&mut self, wapp_id: &str, enabled: bool) -> Result<(), String> {
        if !self.desktop.supports_wapp_management() {
            return Err(t("extensions.page.nativeReadOnly").to_owned());
        }
        let Some(wapp) = self.wapps.iter_mut().find(|wapp| wapp.id == wapp_id) else {
            return Err(t("extensions.native.actionFailed").to_owned());
        };
        if self.wapp_action_pending.is_some() {
            return Err(t("extensions.native.actionFailed").to_owned());
        }
        wapp.enabled = enabled;
        self.wapps_error = None;
        if self.begin_wapp_action(NativeWappAction::SetEnabled {
            id: wapp_id.to_owned(),
            enabled,
        }) {
            Ok(())
        } else {
            self.fetch_wapps();
            let error = t("extensions.native.actionFailed").to_owned();
            self.wapps_error = Some(error.clone());
            Err(error)
        }
    }

    pub fn ask_remove_wapp(&mut self, wapp_id: &str) {
        if !self.desktop.supports_wapp_management() || self.wapp_action_pending.is_some() {
            return;
        }
        let Some(wapp) = self.wapps.iter().find(|wapp| wapp.id == wapp_id) else {
            return;
        };
        let message = t("extensions.page.uninstallMessage").replace("{name}", &wapp.name);
        self.wapp_remove_request = Some(WappRemoveRequest {
            wapp_id: wapp.id.clone(),
            message,
        });
        self.wapp_remove_epoch = self.wapp_remove_epoch.wrapping_add(1);
    }

    pub fn answer_remove_wapp(&mut self, ok: bool) {
        let Some(request) = self.wapp_remove_request.take() else {
            return;
        };
        if !ok {
            return;
        }
        self.wapp_action_error = None;
        if let Err(message) = self.remove_wapp(&request.wapp_id) {
            self.wapp_action_error = Some(message);
        }
    }

    pub fn answer_wapp_session_approval(&mut self, approved: bool) {
        let Some(request) = self.wapp_session_approval.take() else {
            return;
        };
        if let Some(host) = self.wapp_page_surface_host.as_ref() {
            let _ = host.respond_session_approval(
                &request.request_id,
                &request.tab_key,
                &request.wapp_id,
                request.reload_nonce,
                approved,
            );
        }
    }

    pub fn remove_wapp(&mut self, _wapp_id: &str) -> Result<(), String> {
        if !self.desktop.supports_wapp_management() {
            return Err(t("extensions.page.nativeReadOnly").to_owned());
        }
        if self.begin_wapp_action(NativeWappAction::Remove {
            id: _wapp_id.to_owned(),
        }) {
            Ok(())
        } else {
            let error = t("extensions.native.actionFailed").to_owned();
            self.wapps_error = Some(error.clone());
            Err(error)
        }
    }

    pub fn wapp_removed(&mut self, wapp_id: &str) {
        self.wapps.retain(|wapp| wapp.id != wapp_id);
        self.wapps_error = None;
        self.fetch_wapps();
    }

    pub fn open_wapp_page(&mut self, wapp_id: &str) -> bool {
        self.open_wapp_page_at(wapp_id, None)
    }

    pub(crate) fn can_open_wapp_pages(&self) -> bool {
        self.desktop.supports_wapp_list()
            && self.desktop.supports_wapp_pages()
            && self.wapp_page_surface_host.is_some()
    }

    pub(crate) fn open_wapp_page_at(&mut self, wapp_id: &str, page_id: Option<&str>) -> bool {
        if !self.can_open_wapp_pages() {
            return false;
        }
        let Some(tab) =
            crate::views::workspace_pages::resolve_wapp_tab(&self.wapps, wapp_id, page_id)
        else {
            return false;
        };
        self.workspace_tabs
            .open(crate::workspace_tabs_store::WorkspaceTab {
                key: tab.key,
                wapp_id: tab.wapp_id,
                page_id: tab.page_id,
                title: tab.title,
                icon: tab.icon,
                version: tab.version,
            });
        self.select(Section::WorkspacePages);
        true
    }

    pub(crate) fn deliver_wapp_action(&mut self, delivery: NativeWappActionDelivery) -> bool {
        if self.wapp_action_pending != Some(delivery.generation) {
            return false;
        }
        self.wapp_action_pending = None;
        match delivery.result {
            Ok(NativeWappActionOutcome::Installed) => self.install_wapp_succeeded(),
            Ok(NativeWappActionOutcome::Enabled { id, enabled }) => {
                if let Some(wapp) = self.wapps.iter_mut().find(|wapp| wapp.id == id) {
                    wapp.enabled = enabled;
                }
                self.wapp_action_error = None;
                self.wapps_error = None;
                self.fetch_wapps();
            }
            Ok(NativeWappActionOutcome::Removed { id }) => self.wapp_removed(&id),
            Err(NativeWappActionError::Unavailable | NativeWappActionError::Failed) => {
                let error = t("extensions.native.actionFailed").to_owned();
                if self.install_wapp_installing {
                    self.install_wapp_installing = false;
                    self.back_to_install_wapp_select();
                    self.install_wapp_error = Some(error);
                } else {
                    self.wapps_error = Some(error.clone());
                    self.wapp_action_error = Some(error);
                    self.fetch_wapps();
                }
            }
        }
        true
    }

    fn begin_wapp_action(&mut self, action: NativeWappAction) -> bool {
        if self.wapp_action_pending.is_some() {
            return false;
        }
        self.wapp_action_generation = self.wapp_action_generation.wrapping_add(1);
        let generation = self.wapp_action_generation;
        if self.desktop.begin_wapp_action(generation, action) {
            self.wapp_action_pending = Some(generation);
            true
        } else {
            false
        }
    }

    fn reset_install_wapp_flow(&mut self) {
        self.install_wapp_step = InstallWappStep::Select;
        self.install_wapp_preview = None;
        self.install_wapp_inspecting = false;
        self.install_wapp_installing = false;
        self.install_wapp_error = None;
    }
}

#[cfg(test)]
mod tests;
