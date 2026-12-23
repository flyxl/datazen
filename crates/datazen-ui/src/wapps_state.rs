//! AppState method implementations.

#![allow(unused_imports)]
use crate::i18n::t;
use crate::state_def::*;
use crate::types::Section;
use crate::views::{
    InstallWappStep, WappFilter, WappPackageKind, WappPackagePreview, WappPageSummaryVm,
    WappRemoveRequest, WappSummaryVm, WappThemeSummaryVm,
};
use datazen_ui_api::{
    NativeWappAction, NativeWappActionDelivery, NativeWappActionError, NativeWappActionOutcome,
    WappListDelivery, WappListError,
};
use rune::{FileDialogOptions, FileDialogResult, Tx};

impl AppState {
    /// T022: open the install-wapp dialog over the window — React's
    /// `installOpen` in `WappManagementPage.tsx`. The open press (the
    /// "安装插件…" action, `extensions.page.install`) is the wapps
    /// management page's install button (`views/wapps/
    /// wapp_management_page.rs`); the root modal layer (`views/modals.rs`)
    /// mounts the dialog once this runs, exactly as React's portal does.
    pub fn open_install_wapp_dialog(&mut self) {
        self.install_wapp_open = true;
        // A new open is a new body for the dialog base, so its scroll
        // viewport starts at the top (`Dialog::open_epoch`).
        self.install_wapp_epoch = self.install_wapp_epoch.wrapping_add(1);
        self.reset_install_wapp_flow();
    }

    /// T022: close the dialog. React unmounts the component on close, so
    /// its local state resets with it; the same reset keeps a reopen at the
    /// select step with no stale pick data or error.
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

    /// React's `backToSelect`: one step back, the pick data and the error
    /// gone (`InstallWappDialog.tsx:38-44`).
    pub fn back_to_install_wapp_select(&mut self) {
        self.desktop.cancel_wapp_review(self.install_wapp_epoch);
        if let Some(preview) = &self.install_wapp_preview {
            self.desktop.discard_wapp_review(&preview.pick_token);
        }
        self.install_wapp_step = InstallWappStep::Select;
        self.install_wapp_preview = None;
        self.install_wapp_error = None;
    }

    /// React's `handlePick(kind)` (`InstallWappDialog.tsx:47-68`): the
    /// native picker runs first, then the host's validate-only inspect.
    /// The in-flight mark (`inspecting`) spans the pick exactly as React's
    /// `await` did, and the pick itself is real — `tx.open_file` with the
    /// host's own zip filter (`commands/wapps/mod.rs`:
    /// `("Wapp package", ["zip"])`), `tx.open_folder` for the directory
    /// pick, whose filters do not apply.
    pub fn begin_install_wapp_pick(&mut self, kind: WappPackageKind, tx: &mut Tx) {
        if self.install_wapp_inspecting
            || self.install_wapp_installing
            || (self.desktop.wapp_listing_is_read_only()
                && !self.desktop.supports_wapp_zip_review())
        {
            // React: `if (inspecting || installing) return;`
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

    /// The picker's answer (`handlePick`'s `finally` clears `inspecting`
    /// whatever came back): a cancelled pick stays on the select step with
    /// no error (React: `if (!preview) return`), while a picked path and an
    /// unavailable picker both run the inspect seam below.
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
                // The validate-only inspect is a host use case
                // (`inspect_wapp_package`) that the Rune adapter does not
                // carry yet — the wapps host wiring is still ahead of the
                // management page port. The path is not echoed back
                // into an error the way a summary must not carry absolute
                // paths; the answer is the honest error branch React renders
                // from a failed inspect (`handlePick`'s catch).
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
            Some(p) => self.install_wapp_inspected(WappPackagePreview {
                pick_token: p.pick_token,
                package_label: p.label,
                manifest: crate::views::WappManifestVm {
                    name: p.name,
                    version: p.version,
                    author: p.author,
                    description: p.description,
                    permissions: p.permissions,
                },
            }),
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

    /// `handlePick`'s catch: the pick data gone, the error showing
    /// (`setPickToken(null); setPackageLabel(''); setManifest(null);
    /// setError(...)`).
    pub fn install_wapp_inspect_failed(&mut self, error: String) {
        self.install_wapp_preview = None;
        self.install_wapp_error = Some(error);
    }

    /// The inspect answer's success transition: the review step with the
    /// preview the host answered (`handlePick`'s `setPickToken`/
    /// `setPackageLabel`/`setManifest`/`setStep('review')`).
    pub fn install_wapp_inspected(&mut self, preview: WappPackagePreview) {
        self.install_wapp_preview = Some(preview);
        self.install_wapp_step = InstallWappStep::Review;
    }

    /// React's `handleInstall` (`InstallWappDialog.tsx:71-87`): the
    /// confirmed install. Its private review token is consumed by the Native
    /// host worker; the delivered result closes the dialog and refreshes the
    /// installed registry on success.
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
            // React: `if (!pickToken || !manifest || installing) return;`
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

    /// The install answer's success transition — React's try branch:
    /// `backToSelect()`, `onClose()`, `onInstalled()`. The dialog itself
    /// refreshes the store after a successful install
    /// (`InstallWappDialog.tsx:77`: `await useWappStore.getState().fetch()`),
    /// so the transition runs the same refresh here after the host worker
    /// confirms installation.
    pub fn install_wapp_succeeded(&mut self) {
        self.install_wapp_installing = false;
        self.close_install_wapp_dialog();
        self.fetch_wapps();
    }

    // ------------------------------------------------------------------
    // The wapps management page (T072): the wapp store's surface and the
    // page's own actions — React `WappManagementPage.tsx` over
    // `stores/wappStore.ts`.

    /// Read the installed list independently of any active database or picker.
    /// Never overwrite the last valid list with an error.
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
            Ok(wapps) => self.wapps_loaded(
                wapps
                    .into_iter()
                    .map(|wapp| WappSummaryVm {
                        id: wapp.id,
                        name: wapp.name,
                        version: wapp.version,
                        api_version: wapp.api_version,
                        author: wapp.author,
                        description: wapp.description,
                        icon: wapp.icon,
                        enabled: wapp.enabled,
                        permissions: wapp
                            .permissions
                            .into_iter()
                            .map(|permission| permission.as_str().to_owned())
                            .collect(),
                        pages: wapp
                            .pages
                            .into_iter()
                            .map(|page| WappPageSummaryVm {
                                id: page.id,
                                title: page.title,
                                icon: page.icon,
                            })
                            .collect(),
                        themes: wapp
                            .themes
                            .into_iter()
                            .map(|theme| WappThemeSummaryVm {
                                id: theme.id,
                                name: theme.name,
                                modes: theme.modes,
                            })
                            .collect(),
                    })
                    .collect(),
            ),
            Err(problem) => self.wapps_list_problem = Some(problem),
        }
        self.sync_native_theme_pack();
        true
    }

    /// Apply a fresh, verified list.
    pub fn wapps_loaded(&mut self, wapps: Vec<WappSummaryVm>) {
        self.wapps = wapps;
        self.wapps_loaded = true;
        self.wapps_snapshot_known = true;
        self.wapps_error = None;
        self.wapps_list_problem = None;
    }

    /// React's `handleToggle` (`WappManagementPage.tsx:175-186`): the
    /// page-side half of the switch press — clear the action error, run the
    /// store's `setEnabled`, and land the store's error in the page's catch
    /// slot. The success branch's `closeByWapp` (disabling removes the
    /// wapp's workspace tabs) is the workspace-tabs seam: this build's
    /// workspace carries table/query tabs only, so no tab exists to close.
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

    /// React's store `setEnabled` (`wappStore.ts:32-47`): the optimistic flip
    /// and the store's error slot cleared, then persist the state through the
    /// host worker. The installed registry is refreshed after the reply.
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

    /// React's `handleRemove` press half (`WappManagementPage.tsx:188-203`):
    /// the confirm ask the `useConfirmDialog` gate holds — the uninstall
    /// title and the message with the wapp's name resolved at ask time (the
    /// options object the promise carries). A new ask is a fresh mount
    /// (`wapp_remove_epoch`), so the dialog's body starts at the top.
    pub fn ask_remove_wapp(&mut self, wapp_id: &str) {
        if !self.desktop.supports_wapp_management() || self.wapp_action_pending.is_some() {
            return;
        }
        let Some(wapp) = self.wapps.iter().find(|wapp| wapp.id == wapp_id) else {
            // The card only renders wapps the list carries; a vanished row
            // leaves nothing to ask about.
            return;
        };
        let message = t("extensions.page.uninstallMessage").replace("{name}", &wapp.name);
        self.wapp_remove_request = Some(WappRemoveRequest {
            wapp_id: wapp.id.clone(),
            message,
        });
        self.wapp_remove_epoch = self.wapp_remove_epoch.wrapping_add(1);
    }

    /// The confirm dialog's answer (`handleClose(true|false)` resolving the
    /// ask): cancel only clears the ask; confirm clears the page's action
    /// error and runs the store's `remove` (whose seam error lands in the
    /// action slot through the same catch). The dialog unmounts either way.
    pub fn answer_remove_wapp(&mut self, ok: bool) {
        let Some(request) = self.wapp_remove_request.take() else {
            return;
        };
        if !ok {
            // React: `if (!ok) return;` — the wapp stays.
            return;
        }
        self.wapp_action_error = None;
        if let Err(message) = self.remove_wapp(&request.wapp_id) {
            self.wapp_action_error = Some(message);
        }
    }

    /// Answer the host's explicit database-session approval for one page
    /// generation. Closing the dialog, Escape, or cancel all deny the request.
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

    /// React's store `remove` (`wappStore.ts:49-57`): the uninstall command.
    /// Start the confirmed remove use case. The worker owns package deletion;
    /// the delivered success refreshes the list and closes affected tabs when
    /// the workspace page host is available.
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

    /// The remove answer's success transition — the wiring's call once the
    /// adapter uninstalls: the row leaves the list, the store's slot clears,
    /// and the same refresh React's success path runs (`await get().fetch()`).
    pub fn wapp_removed(&mut self, wapp_id: &str) {
        self.wapps.retain(|wapp| wapp.id != wapp_id);
        self.wapps_error = None;
        self.fetch_wapps();
    }

    /// React's `handleOpen` (`WappManagementPage.tsx:205-207`) over
    /// `openWappPage` (`windows/workspace/workspacePages.ts:76-83`): resolve
    /// the wapp (enabled, with pages — the first page the tab would carry),
    /// then the host switch the caller makes of the answer
    /// (`onOpenInWorkspace()` → the workspace mode). Native page opening stays
    /// gated on the adapter's page capability and a platform-provided
    /// isolated Wapp page surface.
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
        let wapps = self.wapps.clone();
        let open_slot: crate::views::workspace_pages::OpenWorkspaceTabSlot<Self> =
            std::rc::Rc::new(|state, tab| {
                state
                    .workspace_tabs
                    .open(crate::workspace_tabs_store::WorkspaceTab {
                        key: tab.key,
                        wapp_id: tab.wapp_id,
                        page_id: tab.page_id,
                        title: tab.title,
                        icon: tab.icon,
                        version: tab.version,
                    });
            });
        let opened = crate::views::workspace_pages::open_wapp_page(
            &wapps, wapp_id, page_id, &open_slot, self,
        );
        if !opened {
            return false;
        }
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

    /// The dialog's full reset — React unmounts the component on close, so
    /// every local field starts over; the open and close paths share it.
    fn reset_install_wapp_flow(&mut self) {
        self.install_wapp_step = InstallWappStep::Select;
        self.install_wapp_preview = None;
        self.install_wapp_inspecting = false;
        self.install_wapp_installing = false;
        self.install_wapp_error = None;
    }
}
