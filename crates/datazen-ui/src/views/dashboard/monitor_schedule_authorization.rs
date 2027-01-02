
use crate::ui::prelude::*;
use std::rc::Rc;

use crate::support::formatters::parse_zoned_instant;
use crate::views::locale_string;


const GAP: f32 = 8.0;
const PAD: f32 = 12.0;
const TEXT_XS: f32 = 12.0;

fn type_xs() -> TextStyle {
    TextStyle::new(TEXT_XS, 400.0)
}


pub use datazen_ui_api::native_dashboard_widget_edit::ScheduleGrant as MonitorGrantVm;


#[derive(Clone, Debug, Default)]
pub struct MonitorScheduleAuthorizationState {
    pub grant: Option<MonitorGrantVm>,
    pub busy: bool,
    pub error: Option<String>,
    pub request_epoch: u64,
    pub dashboard_id: String,
    pub widget_id: String,
}

impl MonitorScheduleAuthorizationState {
    pub fn needs_resync(&self, dashboard_id: &str, widget_id: &str) -> bool {
        self.dashboard_id != dashboard_id || self.widget_id != widget_id
    }

    pub fn begin_resync(&mut self, dashboard_id: &str, widget_id: &str) {
        self.dashboard_id = dashboard_id.to_owned();
        self.widget_id = widget_id.to_owned();
        self.request_epoch = self.request_epoch.saturating_add(1);
        self.grant = None;
        self.error = None;
    }

    pub fn deliver_grant(&mut self, grant: MonitorGrantVm, token: u64) -> bool {
        if token != self.request_epoch {
            return false;
        }
        self.grant = Some(grant);
        true
    }

    pub fn deliver_resync_error(&mut self, reason: String, token: u64) -> bool {
        if token != self.request_epoch {
            return false;
        }
        self.error = Some(reason);
        true
    }

    pub fn begin_change(&mut self) {
        self.busy = true;
        self.error = None;
    }

    pub fn change_resolved_with_grant(&mut self, grant: MonitorGrantVm) {
        self.grant = Some(grant);
        self.busy = false;
    }

    pub fn change_resolved_revoked(&mut self) {
        self.grant = None;
        self.busy = false;
    }

    pub fn change_failed(&mut self, reason: String) {
        self.error = Some(reason);
        self.busy = false;
    }

    pub fn authorized(&self, now_ms: i64) -> bool {
        match self.grant.as_ref() {
            Some(grant) if !grant.revoked => {
                parse_zoned_instant(&grant.expires_at).is_some_and(|ms| ms > now_ms)
            }
            _ => false,
        }
    }

    pub fn status_line(&self, now_ms: i64) -> String {
        if self.authorized(now_ms) {
            if let Some(grant) = &self.grant {
                let time = locale_string(&grant.expires_at);
                return t("dashboard.scheduleAuthorizedUntil").replace("{time}", &time);
            }
        }
        t("dashboard.scheduleUnauthorized").to_owned()
    }
}


type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;

pub struct MonitorScheduleAuthorization<'a, S: 'static> {
    state: &'a MonitorScheduleAuthorizationState,
    dirty: bool,
    now_ms: i64,
    on_authorize: Option<ActionFn<S>>,
    on_revoke: Option<ActionFn<S>>,
}

impl<'a, S: 'static> MonitorScheduleAuthorization<'a, S> {
    pub fn new(state: &'a MonitorScheduleAuthorizationState, now_ms: i64) -> Self {
        Self {
            state,
            dirty: false,
            now_ms,
            on_authorize: None,
            on_revoke: None,
        }
    }

    crate::ui::setters! {
        pub dirty: bool;
    }

    crate::ui::callbacks! {
        on_authorize(&mut S);
        on_revoke(&mut S);
    }

    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);
        let mut section = crate::ui::layout::stack("monitor-schedule-authorization", GAP)
            .radius(k.radius.md)
            .border(1.0, k.c.border_base)
            .padding(PAD)
            .child(
                text(t("dashboard.scheduleAuthorization"))
                    .key("monitor-schedule-title")
                    .font(TextStyle::new(TEXT_XS, 500.0))
                    .color(k.c.text_base),
            )
            .child(
                k.muted_text(t("dashboard.scheduleAuthorizationHint"), type_xs())
                    .key("monitor-schedule-hint")
                    .w_full()
                    .wrap(),
            )
            .child(
                k.muted_text(self.state.status_line(self.now_ms), type_xs())
                    .key("monitor-schedule-status")
                    .w_full()
                    .wrap(),
            );
        if self.dirty {
            section = section.child(
                k.muted_text(t("dashboard.scheduleSaveFirst"), type_xs())
                    .key("monitor-schedule-save-first")
                    .w_full()
                    .wrap(),
            );
        }
        if let Some(error) = &self.state.error {
            section = section.child(
                k.error_text(error.clone(), type_xs())
                    .key("monitor-schedule-error")
                    .w_full()
                    .wrap()
                    .role("alert"),
            );
        }
        section.child(self.actions(&k))
    }

    fn actions(&self, k: &Kit) -> El {
        row()
            .key("monitor-schedule-actions")
            .gap(GAP)
            .child(self.authorize_button(k))
            .child(self.revoke_button(k))
    }

    fn authorize_button(&self, k: &Kit) -> El {
        let disabled = self.state.busy || self.dirty;
        let mut button = Button::new(t("dashboard.scheduleAuthorizeHour"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::Large)
            .disabled(disabled);
        if !disabled {
            button = button.on_optional_press(&self.on_authorize);
        }
        button.build_keyed(k, "monitor-schedule-authorize")
    }

    fn revoke_button(&self, k: &Kit) -> El {
        let no_grant_or_revoked = self
            .state
            .grant
            .as_ref()
            .map_or(true, |grant| grant.revoked);
        let disabled = self.state.busy || no_grant_or_revoked;
        let mut button = button::large(t("dashboard.scheduleRevoke"), ButtonVariant::Ghost)
            .disabled(disabled);
        if !disabled {
            button = button.on_optional_press(&self.on_revoke);
        }
        button.build_keyed(k, "monitor-schedule-revoke")
    }
}
