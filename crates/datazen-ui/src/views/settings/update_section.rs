//! Channel selection, download progress, and restart decisions. Native uses manual_update_section.

use crate::hooks::confirm_dialog::{ConfirmDialogState, ConfirmOptionsVm};
use crate::i18n::t;
use crate::ui::confirm_dialog::ConfirmKind;
use crate::views::settings::manual_update_section::variant_line;
use crate::views::settings::updater::{
    is_updater_supported, UpdateChannel, UpdateCheckResult, UpdatePhase, UpdateProgress,
};

/// GitHub Releases hosts every SKU's installer, including the ones
/// with no updater channel.
pub const RELEASES_URL: &str = "https://github.com/flyxl/datazen/releases";

/// `progressLabel(progress, t)`.
pub fn progress_label(progress: &UpdateProgress) -> String {
    match progress.phase {
        UpdatePhase::Checking => t("settings.updater.checking").to_owned(),
        UpdatePhase::Downloading => {
            // React `if (progress.total)`: a zero total is falsy —
            // the indeterminate sentence.
            if progress.total.map(|total| total > 0).unwrap_or(false) {
                let pct = ((progress.downloaded as f64 / progress.total.unwrap_or(1) as f64)
                    * 100.0)
                    .round()
                    .min(100.0) as u64;
                t("settings.updater.downloading").replace("{pct}", &pct.to_string())
            } else {
                t("settings.updater.downloadingIndeterminate").to_owned()
            }
        }
        UpdatePhase::Installing => t("settings.updater.installing").to_owned(),
        UpdatePhase::Done => {
            t("settings.updater.readyToRestart").replace("{version}", &progress.version)
        }
    }
}

/// Which card renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateFace {
    /// `updateChannel === 'none'` — nothing at all.
    Hidden,
    /// `updateChannel === 'manual'` — the variant sentence + the
    /// Releases button.
    Manual,
    /// The full check / download / restart card.
    Auto,
}

/// What the confirm answer asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestartAsk {
    /// "Restart now" — the host relaunches.
    Relaunch,
    /// "Restart later" — the hint line.
    Stay,
}

/// `UpdateSection`'s state (the busy/status/error triple, the
/// pending restart and the confirm hook's half).
#[derive(Clone, Debug, Default)]
pub struct UpdateSectionState {
    /// The build's channel (host-injected constant).
    pub channel: Option<UpdateChannel>,
    /// The build's variant (host-injected constant).
    pub variant: String,
    /// An action in flight.
    pub busy: bool,
    /// The status sentence (already the display text).
    pub status: Option<String>,
    /// The error sentence (already the display text).
    pub error: Option<String>,
    /// The installed version awaiting a restart.
    pub pending_restart_version: Option<String>,
    /// `useConfirmDialog`'s state.
    pub confirm: ConfirmDialogState,
}

impl UpdateSectionState {
    /// The host-injected build constants decide the face.
    pub fn new(channel: UpdateChannel, variant: &str) -> Self {
        Self {
            channel: Some(channel),
            variant: variant.to_owned(),
            ..Self::default()
        }
    }

    /// Which card renders: `none` → nothing, `manual` → the manual
    /// card, otherwise the full card.
    pub fn face(&self) -> UpdateFace {
        match self.channel {
            Some(UpdateChannel::None) | None => UpdateFace::Hidden,
            Some(UpdateChannel::Manual) => UpdateFace::Manual,
            Some(UpdateChannel::Auto) => UpdateFace::Auto,
        }
    }

    /// `handleCheck`'s preamble: the unsupported guard (the error,
    /// no invoke) then the busy + checking status. Answers whether
    /// the host should run the check.
    pub fn begin_check(&mut self) -> bool {
        if !is_updater_supported(self.channel.unwrap_or(UpdateChannel::None)) {
            self.error = Some(t("settings.updater.unavailable").to_owned());
            return false;
        }
        self.busy = true;
        self.error = None;
        self.status = Some(t("settings.updater.checking").to_owned());
        true
    }

    /// `checkForUpdates`'s answer: the three statuses (`installed`
    /// has no branch in the check handler — the status survives).
    pub fn note_check_result(&mut self, result: &UpdateCheckResult) {
        match result {
            UpdateCheckResult::UpToDate => {
                self.status = Some(t("settings.updater.upToDate").to_owned());
            }
            UpdateCheckResult::Available { version } => {
                self.status = Some(t("settings.updater.available").replace("{version}", version));
            }
            UpdateCheckResult::Error { message } => {
                self.error = Some(message.clone());
                self.status = None;
            }
            UpdateCheckResult::Installed { .. } => {}
        }
        self.busy = false;
    }

    /// `handleDownload`'s preamble: the same unsupported guard, the
    /// busy flag. Answers whether the host should run the download.
    pub fn begin_download(&mut self) -> bool {
        if !is_updater_supported(self.channel.unwrap_or(UpdateChannel::None)) {
            self.error = Some(t("settings.updater.unavailable").to_owned());
            return false;
        }
        self.busy = true;
        self.error = None;
        true
    }

    /// `downloadAndInstallUpdate`'s progress callback.
    pub fn note_progress(&mut self, progress: &UpdateProgress) {
        self.status = Some(progress_label(progress));
    }

    /// `downloadAndInstallUpdate`'s answer. The installed arm arms
    /// the restart confirm and returns its request id (busy stays
    /// set until the answer); every other arm clears busy.
    pub fn note_download_result(&mut self, result: &UpdateCheckResult) -> Option<u64> {
        match result {
            UpdateCheckResult::UpToDate => {
                self.status = Some(t("settings.updater.upToDate").to_owned());
                self.busy = false;
                None
            }
            UpdateCheckResult::Installed { version } => {
                self.pending_restart_version = Some(version.clone());
                self.status =
                    Some(t("settings.updater.readyToRestart").replace("{version}", version));
                let message = t("settings.updater.restartPrompt").replace("{version}", version);
                let id = self.confirm.open(ConfirmOptionsVm {
                    title: t("settings.updater.title").to_owned(),
                    message,
                    confirm_label: Some(t("settings.updater.restartNow").to_owned()),
                    cancel_label: Some(t("settings.updater.restartLater").to_owned()),
                    kind: ConfirmKind::Info,
                    ..ConfirmOptionsVm::default()
                });
                Some(id)
            }
            UpdateCheckResult::Error { message } => {
                self.error = Some(message.clone());
                self.status = None;
                self.busy = false;
                None
            }
            UpdateCheckResult::Available { .. } => {
                // No branch in the download handler — just the busy
                // clear.
                self.busy = false;
                None
            }
        }
    }

    /// The restart confirm's answer: "now" relaunches (busy stays
    /// set — the await never cleared it, and the app exits),
    /// "later" takes the hint.
    pub fn note_confirm_answer(&mut self, answer: bool) -> RestartAsk {
        let _ = self.confirm.answer_pending(answer);
        if answer {
            RestartAsk::Relaunch
        } else {
            let version = self.pending_restart_version.clone().unwrap_or_default();
            self.status =
                Some(t("settings.updater.restartLaterHint").replace("{version}", &version));
            self.busy = false;
            RestartAsk::Stay
        }
    }

    /// The download path's relaunch failure: the error, the busy
    /// clear, then the hint line (the `catch` falls through to the
    /// `setStatus` after the `if`).
    pub fn note_download_relaunch_error(&mut self, message: &str) {
        self.error = Some(message.to_owned());
        self.busy = false;
        let version = self.pending_restart_version.clone().unwrap_or_default();
        self.status = Some(t("settings.updater.restartLaterHint").replace("{version}", &version));
    }

    /// `handleRestart`'s preamble: busy + a clean error slate (no
    /// unsupported guard — React's own has none either).
    pub fn begin_restart(&mut self) -> bool {
        self.busy = true;
        self.error = None;
        true
    }

    /// The restart button's relaunch failure: the error and the
    /// busy clear, no hint line.
    pub fn note_restart_error(&mut self, message: &str) {
        self.error = Some(message.to_owned());
        self.busy = false;
    }

    /// `ManualUpdateSection`'s variant sentence.
    pub fn manual_variant_line(&self) -> String {
        variant_line(&self.variant)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_follows_the_channel() {
        assert_eq!(
            UpdateSectionState::new(UpdateChannel::None, "all").face(),
            UpdateFace::Hidden
        );
        assert_eq!(
            UpdateSectionState::new(UpdateChannel::Manual, "all").face(),
            UpdateFace::Manual
        );
        assert_eq!(
            UpdateSectionState::new(UpdateChannel::Auto, "all").face(),
            UpdateFace::Auto
        );
        // The default (no injected channel) hides — the None arm.
        assert_eq!(UpdateSectionState::default().face(), UpdateFace::Hidden);
    }

    #[test]
    fn an_unsupported_check_refuses_without_busy() {
        let mut state = UpdateSectionState::new(UpdateChannel::Manual, "all");
        assert!(!state.begin_check());
        assert_eq!(
            state.error.as_deref(),
            Some(t("settings.updater.unavailable"))
        );
        assert!(!state.busy, "no invoke armed");
        assert_eq!(state.status, None);
        // The manual channel's download refuses the same way.
        assert!(!state.begin_download());
    }

    #[test]
    fn the_check_answers_set_the_status() {
        let mut state = UpdateSectionState::new(UpdateChannel::Auto, "all");
        assert!(state.begin_check());
        assert!(state.busy);
        assert_eq!(
            state.status.as_deref(),
            Some(t("settings.updater.checking"))
        );
        state.note_check_result(&UpdateCheckResult::UpToDate);
        assert_eq!(
            state.status.as_deref(),
            Some(t("settings.updater.upToDate"))
        );
        assert!(!state.busy);
        assert!(state.begin_check());
        state.note_check_result(&UpdateCheckResult::Available {
            version: "1.2.0".to_owned(),
        });
        assert_eq!(
            state.status,
            Some(t("settings.updater.available").replace("{version}", "1.2.0"))
        );
        state.note_check_result(&UpdateCheckResult::Error {
            message: "net down".to_owned(),
        });
        assert_eq!(state.error.as_deref(), Some("net down"));
        assert_eq!(state.status, None, "the error clears the status");
    }

    #[test]
    fn the_progress_label_walks_its_phases() {
        let progress = |phase: UpdatePhase, downloaded: u64, total: Option<u64>, version: &str| {
            UpdateProgress {
                phase,
                downloaded,
                total,
                version: version.to_owned(),
            }
        };
        assert_eq!(
            progress_label(&progress(UpdatePhase::Checking, 0, None, "")),
            t("settings.updater.checking")
        );
        assert_eq!(
            progress_label(&progress(UpdatePhase::Installing, 0, None, "")),
            t("settings.updater.installing")
        );
        // 50 of 200 bytes → 25%.
        assert_eq!(
            progress_label(&progress(UpdatePhase::Downloading, 50, Some(200), "")),
            t("settings.updater.downloading").replace("{pct}", "25")
        );
        // The clamp at 100.
        assert_eq!(
            progress_label(&progress(UpdatePhase::Downloading, 500, Some(200), "")),
            t("settings.updater.downloading").replace("{pct}", "100")
        );
        // No total (or a falsy zero) → the indeterminate sentence.
        assert_eq!(
            progress_label(&progress(UpdatePhase::Downloading, 50, None, "")),
            t("settings.updater.downloadingIndeterminate")
        );
        assert_eq!(
            progress_label(&progress(UpdatePhase::Downloading, 50, Some(0), "")),
            t("settings.updater.downloadingIndeterminate")
        );
        assert_eq!(
            progress_label(&progress(UpdatePhase::Done, 0, None, "1.2.0")),
            t("settings.updater.readyToRestart").replace("{version}", "1.2.0")
        );
    }

    #[test]
    fn the_download_progress_and_settle() {
        let mut state = UpdateSectionState::new(UpdateChannel::Auto, "all");
        assert!(state.begin_download());
        assert!(state.busy);
        state.note_progress(&UpdateProgress {
            phase: UpdatePhase::Downloading,
            downloaded: 10,
            total: Some(100),
            version: String::new(),
        });
        assert_eq!(
            state.status,
            Some(t("settings.updater.downloading").replace("{pct}", "10"))
        );
        // An up-to-date answer settles without a confirm.
        assert_eq!(
            state.note_download_result(&UpdateCheckResult::UpToDate),
            None
        );
        assert!(!state.busy);
        assert_eq!(
            state.status.as_deref(),
            Some(t("settings.updater.upToDate"))
        );
    }

    #[test]
    fn an_installed_download_arms_the_restart_confirm() {
        let mut state = UpdateSectionState::new(UpdateChannel::Auto, "all");
        state.begin_download();
        let id = state.note_download_result(&UpdateCheckResult::Installed {
            version: "1.3.0".to_owned(),
        });
        let id = id.expect("the installed arm arms the confirm");
        assert_eq!(state.pending_restart_version.as_deref(), Some("1.3.0"));
        assert_eq!(
            state.status,
            Some(t("settings.updater.readyToRestart").replace("{version}", "1.3.0"))
        );
        assert!(state.busy, "busy until the confirm answers");
        assert!(state.confirm.is_open());
        // The prompt's own text.
        let options = state.confirm.pending.clone().expect("the options");
        assert_eq!(options.title, t("settings.updater.title"));
        assert_eq!(
            options.message,
            t("settings.updater.restartPrompt").replace("{version}", "1.3.0")
        );
        assert_eq!(
            options.confirm_label.as_deref(),
            Some(t("settings.updater.restartNow"))
        );
        assert_eq!(
            options.cancel_label.as_deref(),
            Some(t("settings.updater.restartLater"))
        );
        // A stale answer (wrong id) never resolves.
        assert_eq!(state.confirm.answer(id + 1, true), None);
    }

    #[test]
    fn restart_later_takes_the_hint() {
        let mut state = UpdateSectionState::new(UpdateChannel::Auto, "all");
        state.begin_download();
        state.note_download_result(&UpdateCheckResult::Installed {
            version: "1.3.0".to_owned(),
        });
        assert_eq!(state.note_confirm_answer(false), RestartAsk::Stay);
        assert!(!state.busy);
        assert_eq!(
            state.status,
            Some(t("settings.updater.restartLaterHint").replace("{version}", "1.3.0"))
        );
        assert!(!state.confirm.is_open());
        // The pending restart survives (the button face flipped).
        assert_eq!(state.pending_restart_version.as_deref(), Some("1.3.0"));
    }

    #[test]
    fn restart_now_stays_busy_and_a_failure_takes_the_hint() {
        let mut state = UpdateSectionState::new(UpdateChannel::Auto, "all");
        state.begin_download();
        state.note_download_result(&UpdateCheckResult::Installed {
            version: "1.4.0".to_owned(),
        });
        assert_eq!(state.note_confirm_answer(true), RestartAsk::Relaunch);
        assert!(state.busy, "the await holds it through the relaunch");
        assert!(state.error.is_none());
        // The relaunch failed: the catch's error + hint.
        state.note_download_relaunch_error("relaunch refused");
        assert_eq!(state.error.as_deref(), Some("relaunch refused"));
        assert!(!state.busy);
        assert_eq!(
            state.status,
            Some(t("settings.updater.restartLaterHint").replace("{version}", "1.4.0"))
        );
    }

    #[test]
    fn the_restart_button_path_has_no_hint() {
        let mut state = UpdateSectionState::new(UpdateChannel::Auto, "all");
        state.pending_restart_version = Some("1.4.0".to_owned());
        assert!(state.begin_restart());
        assert!(state.busy);
        assert!(state.error.is_none());
        state.note_restart_error("exit failed");
        assert_eq!(state.error.as_deref(), Some("exit failed"));
        assert!(!state.busy);
        // Unlike the download path: the ready line survives.
        assert_eq!(state.status, None);
    }

    #[test]
    fn the_manual_card_names_the_variant() {
        let state = UpdateSectionState::new(UpdateChannel::Manual, "akulaku");
        assert_eq!(
            state.manual_variant_line(),
            t("settings.updater.manualVariant").replace("{variant}", "akulaku")
        );
    }
}
