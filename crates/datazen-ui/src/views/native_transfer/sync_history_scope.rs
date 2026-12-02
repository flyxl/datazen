//! A recovered history run starts at scope review. The comparison still requires a press.

use crate::{
    i18n::t,
    native_transfer_state::SyncRecoveryScope,
    state_def::AppState,
    ui::{dialog::focused_enter, kit::kit},
};
use datazen_ui_api::native_transfer::NativeSyncHistoryReview;
use rune::{col, tok, El};
use rune_kit::{Button, ButtonVariant, ControlSize};

const COMPARE: &str = "native-sync-compare";
const CONFIRM: &str = "data-sync-reconfirm-scope";

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> Option<El> {
    let (status, requires_review) = match state.native_transfer.sync_recovery_scope? {
        SyncRecoveryScope::Restored => ("migrationHistory.syncReconcileProfileReady", false),
        SyncRecoveryScope::Reviewed => ("sync.executionUnknown", false),
        SyncRecoveryScope::Review(reason) => (
            match reason {
                NativeSyncHistoryReview::MissingProfile => {
                    "migrationHistory.syncReconcileNeedsScope"
                }
                NativeSyncHistoryReview::ChangedProfile => {
                    "migrationHistory.syncReconcileProfileChanged"
                }
                NativeSyncHistoryReview::UnavailableScope => {
                    "migrationHistory.syncReconcileScopeUnavailable"
                }
            },
            true,
        ),
    };
    let mut panel = col().w_full().gap(8.0).child(
        super::label("native-sync-history-status", t(status), theme)
            .role("status")
            .wrap(),
    );
    if requires_review {
        panel = panel
            .key("data-sync-recovery-scope-review")
            .child(keyboard_button(
                CONFIRM,
                t("migrationHistory.syncReconcileConfirmScope"),
                dark,
                state.native_transfer.can_review_sync_scope(),
                AppState::confirm_native_sync_history_scope,
            ));
    }
    Some(panel)
}

pub(super) fn comparison_button(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    const LABEL: &str = "Preview row differences";
    if state.native_transfer.sync_recovery_scope.is_none() {
        return super::button(COMPARE, LABEL, theme, AppState::preview_native_sync);
    }
    keyboard_button(
        COMPARE,
        LABEL,
        dark,
        !state.native_transfer.needs_sync_scope_review(),
        AppState::preview_native_sync,
    )
}

fn keyboard_button(
    key: &'static str,
    label: &str,
    dark: bool,
    enabled: bool,
    on_press: fn(&mut AppState),
) -> El {
    let mut button = Button::new(label)
        .variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .disabled(!enabled);
    if enabled {
        button = button.on_press(on_press);
    }
    let element = button.build(kit(dark)).key(key);
    if enabled {
        focused_enter(element, key.into(), move |state, _| on_press(state))
    } else {
        element
    }
}
