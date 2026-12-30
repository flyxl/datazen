//! Optional Linux startup recorder consent. Neither rendering nor a read saves consent.
use crate::ui::button::{self, KeyedButton};
use crate::ui::typography;
use std::rc::Rc;

use datazen_ui_api::{
    NativeStartupDiagnosticsStatus as Status, NativeStartupDiagnosticsWrite as Write,
};
use rune::{
    row,
    tok::{self},
    El, Key, Mods,
};
use rune_kit::ButtonVariant;

use super::settings_ui::{toggle_row, ToggleRow};
use crate::{i18n::t, state_def::AppState, types::Section, ui::kit::kit};

const PANEL: &str = "settings-startup-diagnostics";
const TOGGLE: &str = "settings-startup-diagnostics-save";
const SWITCH: &str = "settings-startup-diagnostics-save-switch";
const CHECK: &str = "settings-startup-diagnostics-check";

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Panel {
    revision: u64,
    status: Option<Status>,
    notice: Option<Write>,
}

impl Panel {
    pub(crate) fn replace(&mut self, status: Option<Status>) {
        self.revision = self.revision.wrapping_add(1);
        self.status = status;
    }

    pub(crate) fn retire(&mut self) -> bool {
        if self.status.is_none() {
            return false;
        }
        self.replace(None);
        self.notice = None;
        true
    }

    fn action(&self) -> Option<(&str, bool)> {
        match self.status.as_ref()? {
            Status::NotConfigured { enable_token } | Status::Disabled { enable_token } => {
                Some((enable_token.as_deref()?, true))
            }
            Status::Enabled { disable_token } => Some((disable_token.as_deref()?, false)),
            Status::Busy | Status::Unavailable => None,
        }
    }
}

fn owns(state: &AppState, revision: u64) -> bool {
    state.active == Section::Settings
        && state.settings_section() == "logging"
        && state.settings_content.native_startup_diagnostics.revision == revision
}

fn choose(state: &mut AppState, revision: u64, token: &str, enabled: bool) {
    if !owns(state, revision) {
        return;
    }
    let panel = &mut state.settings_content.native_startup_diagnostics;
    if panel.action() != Some((token, enabled)) {
        return;
    }
    // Consume the mounted action before dispatch. The host independently checks
    // and consumes the token, and compares its persisted revision before writing.
    panel.replace(None);
    let write = state.desktop.set_native_startup_diagnostics(token, enabled);
    let verified = match write {
        Write::Saved | Write::Unchanged | Write::Stale => state
            .desktop
            .read_native_startup_diagnostics()
            .unwrap_or(Status::Unavailable),
        Write::Busy => Status::Busy,
        Write::Unavailable | Write::SavedDurabilityUnknown => Status::Unavailable,
    };
    panel.replace(Some(verified));
    panel.notice = Some(write);
}

fn check_again(state: &mut AppState, revision: u64) {
    if !owns(state, revision) {
        return;
    }
    let status = state
        .desktop
        .read_native_startup_diagnostics()
        .unwrap_or(Status::Unavailable);
    let panel = &mut state.settings_content.native_startup_diagnostics;
    panel.replace(Some(status));
    // A read verifies the visible value, not whether an earlier rename was
    // durable. Preserve that notice until another explicit write or route exit.
    if panel.notice != Some(Write::SavedDurabilityUnknown) {
        panel.notice = None;
    }
}

pub(super) fn view(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    layer: &mut Vec<El>,
) -> Option<El> {
    let panel = &state.settings_content.native_startup_diagnostics;
    let status = panel.status.as_ref()?;
    let revision = panel.revision;
    let k = kit(dark);
    let prose = |key: &str, message: &str| {
        typography::secondary_label(theme, t(message).to_owned())
            .key(key.to_owned())
            .w_full()
            .wrap()
    };
    let label = t("settings.startupDiagnosticFiles");
    let mut body = crate::ui::layout::stack(PANEL, 8.0).pt(12.0);
    if let Some((token, enabled)) = panel.action() {
        let token = token.to_owned();
        let keyboard_token = token.clone();
        body = body.child(
            toggle_row(
                &k,
                layer,
                ToggleRow {
                    key: TOGGLE.into(),
                    label,
                    hint: None,
                    checked: !enabled,
                    disabled: false,
                },
                Rc::new(move |state, next| choose(state, revision, &token, next)),
            )
            .on_key(move |state: &mut AppState, event, tx| {
                // Rune already dispatches Space through the switch's own press
                // callback. Add unmodified Enter only when this switch is focused.
                if event.key != Key::Enter
                    || event.mods != Mods::default()
                    || tx.focused() != Some(SWITCH)
                {
                    return false;
                }
                if !tx.key_repeat() {
                    choose(state, revision, &keyboard_token, enabled);
                }
                true
            }),
        );
    } else {
        // No switch whose disabled/unchecked visual could pretend a failed
        // read verified "Off" or that a read-only route can revoke consent.
        body = body.child(
            typography::label(theme, label.to_owned())
                .key("settings-startup-diagnostics-title")
                .wrap(),
        );
    }

    let status_message = match status {
        Status::NotConfigured {
            enable_token: Some(_),
        } => "settings.startupDiagnosticDefaultOff",
        Status::Disabled {
            enable_token: Some(_),
        } => "settings.startupDiagnosticOff",
        Status::Enabled {
            disable_token: Some(_),
        } => "settings.startupDiagnosticOn",
        Status::NotConfigured { enable_token: None } | Status::Disabled { enable_token: None } => {
            "settings.startupDiagnosticReadOnlyOff"
        }
        Status::Enabled {
            disable_token: None,
        } => "settings.startupDiagnosticReadOnlyOn",
        Status::Busy => "settings.startupDiagnosticBusy",
        Status::Unavailable => "settings.startupDiagnosticUnavailable",
    };
    body = body
        .child(prose("settings-startup-diagnostics-status", status_message).role("status"))
        .child(prose(
            "settings-startup-diagnostics-effects",
            "settings.startupDiagnosticEffects",
        ))
        .child(prose(
            "settings-startup-diagnostics-budget",
            "settings.startupDiagnosticBudget",
        ));

    let notice = match panel.notice {
        Some(Write::Saved) => Some("settings.startupDiagnosticSaved"),
        Some(Write::Unchanged) => Some("settings.startupDiagnosticUnchanged"),
        Some(Write::Stale) => Some("settings.startupDiagnosticStale"),
        Some(Write::SavedDurabilityUnknown) => Some("settings.startupDiagnosticUncertain"),
        Some(Write::Busy | Write::Unavailable) | None => None,
    };
    if let Some(message) = notice {
        body = body.child(prose("settings-startup-diagnostics-notice", message).role("status"));
    }

    if panel.action().is_none() {
        let refresh = button::regular(
            t("settings.startupDiagnosticCheckAgain"),
            ButtonVariant::Ghost,
        )
        .build_keyed(&k, CHECK)
        .focusable(true)
        .on_press(move |state: &mut AppState| check_again(state, revision))
        .on_key(move |state: &mut AppState, event, tx| {
            if event.key != Key::Enter
                || event.mods != Mods::default()
                || tx.focused() != Some(CHECK)
            {
                return false;
            }
            if !tx.key_repeat() {
                check_again(state, revision);
            }
            true
        });
        body = body.child(row().w_full().child(refresh));
    }

    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        types::LogLevel, AdapterDelivery, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
        DesktopAdapter, TablePage,
    };
    use rune::{Env, KeyEvent, Runtime};
    use std::cell::{Cell, RefCell};

    #[derive(Clone)]
    struct Spy {
        status: Rc<RefCell<Option<Status>>>,
        logging: Option<Result<LogLevel, ()>>,
        next: Rc<Cell<Write>>,
        reads: Rc<Cell<usize>>,
        invalidated: Rc<Cell<usize>>,
        writes: Rc<RefCell<Vec<(String, bool)>>>,
        deliveries: Rc<RefCell<Vec<AdapterDelivery>>>,
    }

    impl Spy {
        fn new(status: Option<Status>) -> Self {
            Self {
                status: Rc::new(RefCell::new(status)),
                logging: Some(Ok(LogLevel::Info)),
                next: Rc::new(Cell::new(Write::Saved)),
                reads: Rc::new(Cell::new(0)),
                invalidated: Rc::new(Cell::new(0)),
                writes: Rc::new(RefCell::new(Vec::new())),
                deliveries: Rc::new(RefCell::new(Vec::new())),
            }
        }
    }

    datazen_ui_api::default_desktop_ports!(Spy, except ApplicationPort);

    impl datazen_ui_api::ports::ApplicationPort for Spy {
        fn read_native_logging_level(&self) -> Option<Result<LogLevel, ()>> {
            self.logging
        }

        fn read_native_startup_diagnostics(&self) -> Option<Status> {
            self.reads.set(self.reads.get() + 1);
            self.status.borrow().clone()
        }

        fn set_native_startup_diagnostics(&mut self, token: &str, enabled: bool) -> Write {
            self.writes.borrow_mut().push((token.into(), enabled));
            self.next.get()
        }

        fn invalidate_native_startup_diagnostics(&mut self) {
            self.invalidated.set(self.invalidated.get() + 1);
        }
    }

    impl datazen_ui_api::ports::ConnectionPort for Spy {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::TablePort for Spy {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            Err("not used".into())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("not used".into())
        }
    }

    impl DesktopAdapter for Spy {
        fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
            std::mem::take(&mut *self.deliveries.borrow_mut())
        }
    }

    fn mounted(spy: &Spy, size: (f32, f32)) -> Runtime<AppState> {
        let mut state = AppState::default();
        state.desktop = Box::new(spy.clone());
        state.open_settings(Some("logging"));
        let mut rt = Runtime::new(state, crate::app::view, size, Env::new(false, 1.0));
        draw(&mut rt);
        rt
    }

    fn draw(rt: &mut Runtime<AppState>) {
        rt.settle_all();
        rt.frame(0.0);
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        draw(rt);
    }

    fn off(token: &str) -> Status {
        Status::Disabled {
            enable_token: Some(token.into()),
        }
    }

    fn on(token: &str) -> Status {
        Status::Enabled {
            disable_token: Some(token.into()),
        }
    }

    #[test]
    fn mounted_startup_diagnostics_toggles_exact_token_on_pointer_and_space_only() {
        let spy = Spy::new(Some(Status::NotConfigured {
            enable_token: Some("first-token".into()),
        }));
        let mut rt = mounted(&spy, (960.0, 640.0));
        assert_eq!(spy.reads.get(), 1);
        assert!(spy.writes.borrow().is_empty());
        assert!(rt.find(PANEL).is_some());
        assert!(rt.find("settings-log-level-trigger").is_some());
        assert!(rt.find("settings-log-path").is_none());
        assert!(rt.find("settings-open-log-dir").is_none());
        assert!(rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(SWITCH) && e.role == "switch" && e.focusable));

        let initial = rt
            .state
            .settings_content
            .native_startup_diagnostics
            .revision;
        *spy.status.borrow_mut() = Some(on("second-token"));
        click(&mut rt, SWITCH);
        assert_eq!(&*spy.writes.borrow(), &[("first-token".into(), true)]);
        assert_eq!(spy.reads.get(), 2);
        assert!(rt.find("settings-startup-diagnostics-notice").is_some());
        choose(&mut rt.state, initial, "first-token", true);
        assert_eq!(
            spy.writes.borrow().len(),
            1,
            "mounted action may not be replayed"
        );

        *spy.status.borrow_mut() = Some(off("third-token"));
        rt.update(|_, tx| tx.focus(SWITCH, true));
        rt.frame(0.0);
        rt.key(KeyEvent {
            key: Key::Text(" ".into()),
            mods: Mods::default(),
        });
        draw(&mut rt);
        assert_eq!(
            &*spy.writes.borrow(),
            &[("first-token".into(), true), ("second-token".into(), false)]
        );
        assert_eq!(spy.reads.get(), 3);
        assert_eq!(
            rt.state
                .settings_content
                .native_startup_diagnostics
                .action(),
            Some(("third-token", true))
        );
    }

    #[test]
    fn mounted_startup_diagnostics_unsupported_busy_and_read_only_are_passive() {
        for status in [
            None,
            Some(Status::Busy),
            Some(Status::Unavailable),
            Some(Status::Disabled { enable_token: None }),
            Some(Status::Enabled {
                disable_token: None,
            }),
        ] {
            let supported = status.is_some();
            let mut spy = Spy::new(status);
            spy.logging = Some(Err(()));
            let rt = mounted(&spy, (1440.0, 900.0));
            assert_eq!(rt.find(PANEL).is_some(), supported);
            assert_eq!(rt.find(CHECK).is_some(), supported);
            assert!(rt.find("settings-logging-unavailable").is_some());
            assert!(rt.find(SWITCH).is_none());
            assert!(spy.writes.borrow().is_empty());
        }
    }

    #[test]
    fn mounted_startup_diagnostics_stale_refreshes_without_dispatching_a_second_write() {
        let spy = Spy::new(Some(off("stale-token")));
        let mut rt = mounted(&spy, (960.0, 640.0));
        spy.next.set(Write::Stale);
        *spy.status.borrow_mut() = Some(on("fresh-token"));
        click(&mut rt, SWITCH);
        assert_eq!(&*spy.writes.borrow(), &[("stale-token".into(), true)]);
        assert_eq!(spy.reads.get(), 2);
        let panel = &rt.state.settings_content.native_startup_diagnostics;
        assert_eq!(panel.notice, Some(Write::Stale));
        assert_eq!(panel.action(), Some(("fresh-token", false)));
    }

    #[test]
    fn mounted_startup_diagnostics_uncertain_off_never_reports_saved_on_readback() {
        let spy = Spy::new(Some(on("revoke-token")));
        let mut rt = mounted(&spy, (960.0, 640.0));
        spy.next.set(Write::SavedDurabilityUnknown);
        *spy.status.borrow_mut() = Some(off("after-recheck"));
        click(&mut rt, SWITCH);
        assert_eq!(&*spy.writes.borrow(), &[("revoke-token".into(), false)]);
        assert_eq!(spy.reads.get(), 1);
        assert!(rt.find(CHECK).is_some());
        assert!(rt.find(SWITCH).is_none());
        click(&mut rt, CHECK);
        assert_eq!(spy.reads.get(), 2);
        let panel = &rt.state.settings_content.native_startup_diagnostics;
        assert_eq!(panel.notice, Some(Write::SavedDurabilityUnknown));
        assert_eq!(panel.action(), Some(("after-recheck", true)));
        assert_eq!(spy.writes.borrow().len(), 1);
    }

    #[test]
    fn mounted_startup_diagnostics_async_workspace_transition_revokes_consent_action() {
        let spy = Spy::new(Some(off("mounted-consent")));
        let mut rt = mounted(&spy, (960.0, 640.0));
        rt.poll = Some(crate::app::app_poll);
        let mounted_revision = rt
            .state
            .settings_content
            .native_startup_diagnostics
            .revision;
        rt.state.read_generation = 8;
        let delivery = |generation, catalog| AdapterDelivery::ConnectionOpened {
            generation,
            id: "fixture-only".into(),
            catalog,
        };
        let empty_catalog = || {
            Ok(Catalog {
                databases: Vec::new(),
            })
        };

        spy.deliveries.borrow_mut().extend([
            delivery(7, empty_catalog()),
            delivery(8, Err("fixture failure".into())),
        ]);
        draw(&mut rt);
        assert_eq!(rt.state.active, Section::Settings);
        assert!(rt.find(SWITCH).is_some());
        assert_eq!(
            spy.invalidated.get(),
            0,
            "stale/failed jobs leave Settings mounted"
        );

        spy.deliveries
            .borrow_mut()
            .push(delivery(8, empty_catalog()));
        draw(&mut rt);
        assert_eq!(rt.state.active, Section::Workspace);
        assert!(rt.find(PANEL).is_none());
        assert_eq!(spy.invalidated.get(), 1, "host token must be retired");
        choose(&mut rt.state, mounted_revision, "mounted-consent", true);
        draw(&mut rt);
        assert_eq!(
            spy.invalidated.get(),
            1,
            "subsequent polls must not revoke again"
        );
        assert_eq!(spy.reads.get(), 1);
        assert!(spy.writes.borrow().is_empty());
    }

    #[test]
    fn mounted_startup_diagnostics_route_exit_invalidates_action_even_if_token_repeats() {
        let spy = Spy::new(Some(off("same-test-token")));
        let mut rt = mounted(&spy, (960.0, 640.0));
        let first = rt
            .state
            .settings_content
            .native_startup_diagnostics
            .revision;
        rt.update(|state, _| state.set_settings_section("general"));
        draw(&mut rt);
        assert!(rt.find(PANEL).is_none());
        assert_eq!(spy.invalidated.get(), 1);
        rt.update(|state, _| state.set_settings_section("logging"));
        draw(&mut rt);
        assert!(rt.find(SWITCH).is_some());
        choose(&mut rt.state, first, "same-test-token", true);
        rt.update(|state, _| state.leave_settings());
        assert_eq!(spy.invalidated.get(), 2);
        draw(&mut rt);
        assert!(rt.find(PANEL).is_none());
        assert!(spy.writes.borrow().is_empty());
    }
}
