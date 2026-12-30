//! An optional, reviewed global settings write for the qualified Native
//! renderer. No render, mount, departure or cancellation writes the setting.
use crate::ui::button::KeyedButton;
use crate::ui::layout;
use crate::ui::typography::KitText;
use crate::{i18n::t, state_def::AppState, types::Section, ui::dialog::on_activate};
use datazen_ui_api::{
    native_table_time_display::{SettingsReview, SettingsSave, SettingsView, SettingsWriteError},
    BuiltinLanguage,
};
use rune::{row, El, Key, Mods, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

const START: &str = "settings-time-display-review";
const SAVE: &str = "settings-time-display-save";
const CANCEL: &str = "settings-time-display-cancel";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    Saved(bool),
    Unchanged,
    Failed(SettingsWriteError),
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Panel {
    route_serial: u64,
    review: Option<SettingsReview>,
    notice: Option<Notice>,
}

fn route(state: &AppState) -> bool {
    state.active == Section::Settings && state.settings_section() == "dataBrowsing"
}

pub(crate) fn retire(state: &mut AppState) -> bool {
    let panel = &mut state.settings_content.native_time_display;
    panel.route_serial = panel.route_serial.wrapping_add(1);
    let notice = panel.notice.take().is_some();
    let review = panel.review.take();
    if let Some(review) = review {
        state
            .desktop
            .retire_native_time_display_settings_review(review.revision);
    }
    notice || review.is_some()
}

pub(crate) fn retire_if_stale(state: &mut AppState) -> bool {
    let panel = &state.settings_content.native_time_display;
    if !route(state) {
        if panel.review.is_some() || panel.notice.is_some() {
            return retire(state);
        }
        return false;
    }
    if let Some(review) = panel.review {
        if state.desktop.read_native_time_display_settings()
            != Some(SettingsView::Writable {
                enabled: review.enabled,
            })
        {
            retire(state);
            state.settings_content.native_time_display.notice =
                Some(Notice::Failed(SettingsWriteError::Stale));
            return true;
        }
    }
    false
}

fn start(state: &mut AppState, tx: &mut Tx, serial: u64, expected: bool) {
    let panel = &state.settings_content.native_time_display;
    if !route(state)
        || panel.route_serial != serial
        || panel.review.is_some()
        || state.settings_content.open_select.is_some()
        || state.desktop.read_native_time_display_settings()
            != Some(SettingsView::Writable { enabled: expected })
    {
        return;
    }
    let panel = &mut state.settings_content.native_time_display;
    panel.notice = None;
    match state.desktop.begin_native_time_display_settings_review() {
        Ok(review)
            if review.enabled == expected
                && state.desktop.read_native_time_display_settings()
                    == Some(SettingsView::Writable { enabled: expected }) =>
        {
            panel.review = Some(review);
            tx.focus(CANCEL, tx.by_keys());
        }
        Ok(review) => {
            state
                .desktop
                .retire_native_time_display_settings_review(review.revision);
            panel.notice = Some(Notice::Failed(SettingsWriteError::Stale));
        }
        Err(error) => panel.notice = Some(Notice::Failed(error)),
    }
}

fn owns_review(state: &AppState, serial: u64, review: SettingsReview) -> bool {
    let panel = &state.settings_content.native_time_display;
    route(state) && panel.route_serial == serial && panel.review == Some(review)
}

fn cancel(state: &mut AppState, tx: &mut Tx, serial: u64, review: SettingsReview) {
    if owns_review(state, serial, review) {
        retire(state);
        tx.return_focus(START, tx.by_keys());
    }
}

fn save(state: &mut AppState, tx: &mut Tx, serial: u64, review: SettingsReview) {
    if !owns_review(state, serial, review) || state.settings_content.open_select.is_some() {
        return;
    }
    if state.desktop.read_native_time_display_settings()
        != Some(SettingsView::Writable {
            enabled: review.enabled,
        })
    {
        retire(state);
        state.settings_content.native_time_display.notice =
            Some(Notice::Failed(SettingsWriteError::Stale));
        return;
    }

    // Remove the in-flight action before dispatch. The host CAS also
    // consumes/revalidates its exact revision independently.
    let panel = &mut state.settings_content.native_time_display;
    panel.review = None;
    panel.route_serial = panel.route_serial.wrapping_add(1);
    let desired = !review.enabled;
    let result = state
        .desktop
        .write_native_time_display_settings(review.revision, desired);
    let verified = state.desktop.read_native_time_display_settings();
    panel.notice = Some(match result {
        Ok(SettingsSave::Saved { enabled })
            if enabled == desired && verified == Some(SettingsView::Writable { enabled }) =>
        {
            Notice::Saved(enabled)
        }
        Ok(SettingsSave::Unchanged { enabled })
            if enabled == desired && verified == Some(SettingsView::Writable { enabled }) =>
        {
            Notice::Unchanged
        }
        Ok(_) => {
            state
                .desktop
                .retire_native_time_display_settings_review(review.revision);
            Notice::Failed(SettingsWriteError::Persistence)
        }
        Err(error) => {
            state
                .desktop
                .retire_native_time_display_settings_review(review.revision);
            Notice::Failed(error)
        }
    });
    tx.return_focus(START, tx.by_keys());
}

fn action(
    k: &Kit,
    key: &'static str,
    label: &str,
    ghost: bool,
    callback: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    let mut button = Button::new(label).control_size(ControlSize::Regular);
    if ghost {
        button = button.variant(ButtonVariant::Ghost);
    }
    on_activate(
        button.build_keyed(k, key).focusable(true),
        key.to_owned(),
        callback,
    )
}

fn message(language: BuiltinLanguage, notice: Notice) -> &'static str {
    use BuiltinLanguage::{English as En, SimplifiedChinese as Zh};
    use SettingsWriteError as Error;
    match (language, notice) {
        (En, Notice::Saved(true)) => {
            "Saved. In an eligible table, choose Refresh for Time Display."
        }
        (Zh, Notice::Saved(true)) => "已保存。在符合条件的表中，选择「刷新时间显示」。",
        (En, Notice::Saved(false)) => "Saved. Time Display is off; the original values are shown.",
        (Zh, Notice::Saved(false)) => "已保存。时间显示已关闭，表格显示原始值。",
        (En, Notice::Unchanged) => "The requested setting was already saved.",
        (Zh, Notice::Unchanged) => "此选项已保存，无需更改。",
        (En, Notice::Failed(Error::Stale)) => {
            "The saved setting changed. Review it again before saving."
        }
        (Zh, Notice::Failed(Error::Stale)) => "已保存的设置发生变化。请重新检查后再保存。",
        (En, Notice::Failed(Error::Busy)) => "Settings are busy. Nothing was applied here.",
        (Zh, Notice::Failed(Error::Busy)) => "设置正忙，本次未应用更改。",
        (En, Notice::Failed(Error::Unsupported | Error::Refused)) => {
            "Time Display settings cannot be changed here."
        }
        (Zh, Notice::Failed(Error::Unsupported | Error::Refused)) => "此处无法更改时间显示设置。",
        (En, Notice::Failed(Error::Persistence)) => {
            "Could not verify the save. Check the current setting before retrying."
        }
        (Zh, Notice::Failed(Error::Persistence)) => "无法验证是否已保存。请检查当前设置后再试。",
    }
}

pub(super) fn view(state: &AppState, status: SettingsView, k: &Kit) -> El {
    use BuiltinLanguage::{English as En, SimplifiedChinese as Zh};
    let language = state.builtin_language();
    let (title, scope) = match language {
        En => (
            "Time Display (SQLite)",
            "Shows timestamps that already include a time zone as UTC ISO 8601 in eligible read-only SQLite tables. Open the table first, then choose Refresh for Time Display. Original values, edits, copying, and exports are unchanged.",
        ),
        Zh => (
            "时间显示（SQLite）",
            "仅在符合条件的只读 SQLite 表中，把自带时区的时间戳显示为 UTC ISO 8601。先打开表，再选择「刷新时间显示」。原始值、编辑、复制及导出不变。",
        ),
    };
    let prose = |key: &'static str, value: &'static str| {
        k.muted_text(value, k.ty.ui_compact)
            .key(key)
            .w_full()
            .wrap()
    };
    let panel = &state.settings_content.native_time_display;
    let serial = panel.route_serial;
    let mut body = layout::stack("settings-time-display", 8.0)
        .child(k.base_text(title, k.ty.ui_medium))
        .child(prose("settings-time-display-scope", scope));
    let SettingsView::Writable { enabled } = status else {
        let refused = match language {
            En => {
                "The saved configuration could not be verified or is not supported here. Values stay raw and no settings are changed."
            }
            Zh => "无法验证已保存的配置，或此处不支持该配置。继续显示原始值，不会更改任何设置。",
        };
        // No unchecked/disabled switch that could masquerade as verified Off.
        return body.child(prose("settings-time-display-refused", refused).role("status"));
    };
    let committed = match (language, enabled) {
        (En, true) => "Saved: On",
        (En, false) => "Saved: Off",
        (Zh, true) => "已保存：开启",
        (Zh, false) => "已保存：关闭",
    };
    body = body.child(prose("settings-time-display-status", committed).role("status"));
    if let Some(review) = panel.review.filter(|r| r.enabled == enabled) {
        let draft = match (language, !enabled) {
            (En, true) => "Pending change: Enable Time Display.",
            (En, false) => "Pending change: Disable Time Display.",
            (Zh, true) => "待保存：开启时间显示。",
            (Zh, false) => "待保存：关闭时间显示。",
        };
        body = body.child(
            layout::stack("settings-time-display-draft", 6.0)
                .child(prose("settings-time-display-pending", draft).role("status"))
                .child(
                    row()
                        .gap(8.0)
                        .flex_wrap()
                        .child(action(k, CANCEL, t("common.cancel"), true, move |s, tx| {
                            cancel(s, tx, serial, review)
                        }))
                        .child(action(k, SAVE, t("common.save"), false, move |s, tx| {
                            save(s, tx, serial, review)
                        })),
                )
                .on_key(move |s: &mut AppState, event, tx| {
                    if event.key != Key::Escape
                        || event.mods != Mods::default()
                        || !owns_review(s, serial, review)
                    {
                        return false;
                    }
                    if !tx.key_repeat() {
                        cancel(s, tx, serial, review);
                    }
                    true
                }),
        );
    } else if panel.review.is_none() {
        let label = match (language, enabled) {
            (En, false) => "Enable…",
            (En, true) => "Disable…",
            (Zh, false) => "开启…",
            (Zh, true) => "关闭…",
        };
        body = body.child(action(k, START, label, true, move |s, tx| {
            start(s, tx, serial, enabled)
        }));
    }
    if let Some(notice) = panel.notice {
        // Never leave a success announcement beside a later incompatible
        // or differently committed authoritative state.
        if !matches!(notice, Notice::Saved(value) if value != enabled) {
            body = body.child(
                prose("settings-time-display-notice", message(language, notice)).role("status"),
            );
        }
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        native_table_time_display::SettingsRevision, ColumnFilter, ColumnSort, ConnectionProfile,
        DesktopAdapter, TablePage,
    };
    use rune::{Env, Runtime};
    use std::{
        cell::{Cell, RefCell},
        num::NonZeroU64,
        rc::Rc,
    };

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Call {
        Refresh,
        Review(SettingsRevision),
        Retire(SettingsRevision),
        Write(SettingsRevision, bool),
    }

    #[derive(Clone)]
    struct Port {
        view: Rc<Cell<Option<SettingsView>>>,
        next: Rc<Cell<u64>>,
        pending: Rc<Cell<Option<SettingsReview>>>,
        calls: Rc<RefCell<Vec<Call>>>,
        verify_write: Rc<Cell<bool>>,
    }

    impl Port {
        fn new(view: Option<SettingsView>) -> Self {
            Self {
                view: Rc::new(Cell::new(view)),
                next: Rc::new(Cell::new(0)),
                pending: Rc::new(Cell::new(None)),
                calls: Rc::new(RefCell::new(Vec::new())),
                verify_write: Rc::new(Cell::new(true)),
            }
        }

        fn write_count(&self) -> usize {
            self.calls
                .borrow()
                .iter()
                .filter(|call| matches!(call, Call::Write(..)))
                .count()
        }
    }

    datazen_ui_api::default_desktop_ports!(Port, except PreferencesPort);

    impl datazen_ui_api::ports::ConnectionPort for Port {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::PreferencesPort for Port {
        fn read_native_time_display_settings(&self) -> Option<SettingsView> {
            self.view.get()
        }

        fn refresh_native_time_display_settings(&mut self) -> Option<SettingsView> {
            self.calls.borrow_mut().push(Call::Refresh);
            self.view.get()
        }

        fn begin_native_time_display_settings_review(
            &mut self,
        ) -> Result<SettingsReview, SettingsWriteError> {
            let Some(SettingsView::Writable { enabled }) = self.view.get() else {
                return Err(SettingsWriteError::Refused);
            };
            let n = self.next.get() + 1;
            self.next.set(n);
            let revision = SettingsRevision::new(NonZeroU64::new(n).unwrap());
            let review = SettingsReview { revision, enabled };
            self.pending.set(Some(review));
            self.calls.borrow_mut().push(Call::Review(revision));
            Ok(review)
        }

        fn retire_native_time_display_settings_review(&mut self, revision: SettingsRevision) {
            if self
                .pending
                .get()
                .is_some_and(|review| review.revision == revision)
            {
                self.pending.set(None);
                self.calls.borrow_mut().push(Call::Retire(revision));
            }
        }

        fn write_native_time_display_settings(
            &mut self,
            revision: SettingsRevision,
            enabled: bool,
        ) -> Result<SettingsSave, SettingsWriteError> {
            let Some(review) = self.pending.take() else {
                return Err(SettingsWriteError::Stale);
            };
            if review.revision != revision || review.enabled == enabled {
                return Err(SettingsWriteError::Stale);
            }
            self.calls.borrow_mut().push(Call::Write(revision, enabled));
            if self.verify_write.get() {
                self.view.set(Some(SettingsView::Writable { enabled }));
            }
            Ok(SettingsSave::Saved { enabled })
        }
    }

    impl datazen_ui_api::ports::TablePort for Port {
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
            panic!("Settings consent cannot write table cells")
        }
    }

    impl DesktopAdapter for Port {}

    fn draw(rt: &mut Runtime<AppState>) {
        rt.invalidate();
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
    }

    fn mounted(port: &Port) -> Runtime<AppState> {
        let mut state = AppState::default();
        state.desktop = Box::new(port.clone());
        state.open_settings(Some("dataBrowsing"));
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        rt.poll = Some(crate::app::app_poll);
        draw(&mut rt);
        rt
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        draw(rt);
    }

    #[test]
    fn unsupported_and_refused_mount_no_actions_and_make_no_writes() {
        for view in [None, Some(SettingsView::Refused)] {
            let port = Port::new(view);
            let rt = mounted(&port);
            assert!(rt.find(START).is_none() && rt.find(SAVE).is_none());
            assert_eq!(
                rt.find("settings-time-display-refused").is_some(),
                view.is_some()
            );
            assert_eq!(&*port.calls.borrow(), &[Call::Refresh]);
        }
    }

    #[test]
    fn explicit_save_writes_once_cancel_and_route_exit_never_write() {
        let port = Port::new(Some(SettingsView::Writable { enabled: false }));
        let mut rt = mounted(&port);
        click(&mut rt, START);
        let cancelled = port.pending.get().unwrap().revision;
        assert_eq!(port.write_count(), 0);
        click(&mut rt, CANCEL);
        assert!(port.calls.borrow().contains(&Call::Retire(cancelled)));
        assert_eq!(port.write_count(), 0);
        click(&mut rt, START);
        let departed = port.pending.get().unwrap().revision;
        rt.state.set_settings_section("general");
        rt.state.set_settings_section("dataBrowsing");
        draw(&mut rt);
        assert!(port.calls.borrow().contains(&Call::Retire(departed)));
        assert!(rt.find(SAVE).is_none());
        assert_eq!(port.write_count(), 0);

        for desired in [true, false] {
            click(&mut rt, START);
            let review = port.pending.get().unwrap();
            assert_eq!(review.enabled, !desired);
            click(&mut rt, SAVE);
            assert!(port
                .calls
                .borrow()
                .contains(&Call::Write(review.revision, desired)));
            assert_eq!(
                port.view.get(),
                Some(SettingsView::Writable { enabled: desired })
            );
            assert!(rt.find(SAVE).is_none());
        }
        assert_eq!(port.write_count(), 2);
    }

    #[test]
    fn later_unverified_state_retires_mounted_review_and_unverified_save_is_not_success() {
        let off = Some(SettingsView::Writable { enabled: false });
        let port = Port::new(off);
        let mut rt = mounted(&port);
        click(&mut rt, START);
        let stale = port.pending.get().unwrap().revision;
        port.view.set(Some(SettingsView::Refused));
        // Send the click to the stale mounted Save before rendering the newly
        // refused snapshot. Either the click or poll must retire, neither writes.
        click(&mut rt, SAVE);
        assert!(port.calls.borrow().contains(&Call::Retire(stale)));
        assert_eq!(port.write_count(), 0);
        assert!(rt.find(SAVE).is_none());

        port.view.set(off);
        draw(&mut rt);
        click(&mut rt, START);
        port.verify_write.set(false);
        click(&mut rt, SAVE);
        assert_eq!(port.write_count(), 1);
        assert!(matches!(
            rt.state.settings_content.native_time_display.notice,
            Some(Notice::Failed(SettingsWriteError::Persistence))
        ));
    }
}
