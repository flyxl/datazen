use super::*;
use rune::{Env, Runtime};

#[derive(Default)]
struct Portless(Option<Vec<datazen_ui_api::Setting>>);
datazen_ui_api::default_desktop_ports!(Portless, except BackupPort, TransferPort, PreferencesPort);

impl datazen_ui_api::ports::PreferencesPort for Portless {
    fn read_ui_settings(&self) -> Result<Vec<datazen_ui_api::Setting>, String> {
        self.0
            .clone()
            .ok_or_else(|| "fixture preferences unavailable".into())
    }
}

impl datazen_ui_api::ports::BackupPort for Portless {
    fn supports_native_backup(&self) -> bool {
        true
    }
}

impl datazen_ui_api::ports::ConnectionPort for Portless {
    fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for Portless {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&datazen_ui_api::ColumnSort>,
        _: Option<&datazen_ui_api::ColumnFilter>,
    ) -> Result<datazen_ui_api::TablePage, String> {
        Err("unused".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err("unused".into())
    }
}

impl datazen_ui_api::ports::TransferPort for Portless {
    fn supports_native_transfer(&self) -> bool {
        true
    }
}

impl DesktopAdapter for Portless {
    fn poll_jobs(&mut self) -> Vec<datazen_ui_api::AdapterDelivery> {
        panic!("a detached child must not consume the workspace delivery queue")
    }
}

fn child(restore: bool, desktop: impl DesktopAdapter + 'static) -> ChildState {
    ChildState::new(
        restore,
        Box::new(desktop),
        Lifetime {
            life: Rc::new(Cell::new(Life::Opening)),
            opener: None,
        },
    )
}

#[test]
fn backup_window_sizes_match_the_react_reference() {
    assert_eq!(WINDOW_KEY, "backup-singleton");
    assert_eq!(DEFAULT_CLIENT_SIZE, (750.0, 520.0));
    assert_eq!(MINIMUM_CLIENT_SIZE, (600.0, 400.0));
    assert!(DEFAULT_CLIENT_SIZE.0 >= MINIMUM_CLIENT_SIZE.0);
    assert!(DEFAULT_CLIENT_SIZE.1 >= MINIMUM_CLIENT_SIZE.1);
}

#[test]
fn detached_backup_needs_a_port_and_keeps_the_embedded_fallback() {
    let mut state = AppState::default();
    state.desktop = Box::new(Portless::default());
    assert!(!open_backup_or_focus(&mut state, &mut Tx::default()));
    assert!(state.shell.backup_window.is_none());
    state.open_native_backup_tool();
    assert!(state.tools.native_tools_backup_open);
}

#[test]
fn child_state_mounts_the_ported_three_column_window() {
    for size in [DEFAULT_CLIENT_SIZE, MINIMUM_CLIENT_SIZE] {
        let mut child = child(false, Portless::default());
        child.vm.apply_connections_loaded(Vec::new(), Vec::new());
        let mut rt = Runtime::new(child, view, size, Env::new(false, 1.0));
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        let nodes = rt.elements();
        let has = |key: &str| {
            nodes
                .iter()
                .any(|n| !n.exiting && n.key.as_deref() == Some(key))
        };
        assert!(has("backup-window") && has("backup-window-chrome"));
        assert!(has("backup-file-name-row"));
        assert!(!has("datazen-rail") && !has("native-transfer"));
    }
}

#[test]
fn detached_backup_file_picker_cancel_clears_progress_without_starting_a_job() {
    let mut state = child(false, Portless::default());
    state.vm.db_session_id = Some("fixture-session".into());
    state.vm.selected_db = Some("main".into());
    state.session = Some(datazen_ui_api::BackupWindowSession {
        connection_id: "fixture".into(),
        connection_name: "Fixture".into(),
        databases: vec!["main".into()],
        database: "main".into(),
        identity: "fixture-identity".into(),
    });
    let mut rt = Runtime::new(state, view, (1000.0, 700.0), Env::new(false, 1.0));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.update(|_, tx| tx.focus("backup-start-backup", true));
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods::default(),
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.vm.backing);
    assert!(rt.state.picker_open);
    crate::test_support::answer_save_dialog(&mut rt, None);
    assert!(rt.state.vm.can_start());
    assert!(rt.state.vm.status_message.is_empty());
    assert!(rt.state.vm.progress.is_none());
    assert!(rt.state.job.is_none());
    assert!(!rt.state.picker_open);
}

#[test]
fn child_locale_and_system_theme_use_the_port_snapshot() {
    use datazen_ui_api::Setting;

    let locale = BuiltinLanguage::English;
    let child = child(
        false,
        Portless(Some(vec![
            Setting::BuiltinLanguage { locale },
            Setting::Theme { dark: false },
            Setting::ThemeMode {
                mode: "system".into(),
            },
        ])),
    );
    assert_eq!(child.language, locale);
    assert_eq!(child.theme, ThemeMode::System);
    assert!(child.theme.resolve_dark(|| true));
    assert!(!child.theme.resolve_dark(|| false));

    let mut rt = Runtime::new(child, view, DEFAULT_CLIENT_SIZE, Env::new(false, 1.0));
    rt.frame(1.0 / 60.0);
    let title = with_language(locale, || t("common.backupDatabase"));
    assert!(rt.elements().iter().any(|node| {
        !node.exiting
            && node.key.as_deref() == Some("backup-window-title")
            && node.text.as_deref() == Some(title)
    }));
}

#[test]
fn active_restore_defers_close_until_the_worker_settles() {
    for succeeds in [true, false] {
        let mut state = child(true, Portless::default());
        let (sender, receiver) = std::sync::mpsc::channel();
        state.restore_result = Some(receiver);
        assert!(matches!(state.close_response(), rune::CloseResponse::Defer));
        assert!(!poll_child(&mut state, 0.0, &mut Tx::default()));
        assert!(matches!(state.close_response(), rune::CloseResponse::Defer));
        if succeeds {
            sender.send(Ok(())).unwrap();
        } else {
            drop(sender);
        }
        assert!(poll_child(&mut state, 0.0, &mut Tx::default()));
        assert!(matches!(state.close_response(), rune::CloseResponse::Close));
    }
}

#[test]
fn restore_cancels_and_can_retry_the_same_target_after_a_terminal_job() {
    use datazen_ui_api::BackupWindowSession;
    use std::path::PathBuf;

    struct RestorePort {
        reviews: Rc<Cell<u32>>,
        submissions: Rc<Cell<u32>>,
    }
    datazen_ui_api::default_desktop_ports!(RestorePort, except BackupPort);

    impl datazen_ui_api::ports::BackupPort for RestorePort {
        fn open_backup_window_session(
            &mut self,
            connection_id: &str,
            database: Option<&str>,
        ) -> Result<BackupWindowSession, String> {
            assert_eq!(connection_id, "fixture");
            assert_eq!(database, Some("isolated"));
            self.reviews.set(self.reviews.get() + 1);
            Ok(BackupWindowSession {
                connection_id: connection_id.into(),
                connection_name: "Fixture".into(),
                databases: vec!["isolated".into()],
                database: "isolated".into(),
                identity: self.reviews.get().to_string(),
            })
        }

        fn stage_backup_window_restore_input(
            &mut self,
            _: &BackupWindowSession,
            _: &std::path::Path,
        ) -> Result<(), String> {
            Ok(())
        }

        fn poll_backup_window_restore_input(&mut self) -> Option<Result<(), String>> {
            Some(Ok(()))
        }

        fn start_backup_window_restore(
            &mut self,
            session: &BackupWindowSession,
            path: PathBuf,
            overwrite: bool,
        ) -> Result<std::sync::mpsc::Receiver<Result<(), String>>, String> {
            assert!(!overwrite);
            let next = self.submissions.get() + 1;
            assert_eq!(session.identity, next.to_string());
            assert_eq!(session.database, "isolated");
            assert_eq!(path.file_name().unwrap(), "fixture.sql");
            self.submissions.set(next);
            let (sender, receiver) = std::sync::mpsc::channel();
            sender
                .send(if next == 1 {
                    Ok(())
                } else {
                    Err("Fixture failed".into())
                })
                .unwrap();
            Ok(receiver)
        }
    }

    impl datazen_ui_api::ports::ConnectionPort for RestorePort {
        fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::TablePort for RestorePort {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&datazen_ui_api::ColumnSort>,
            _: Option<&datazen_ui_api::ColumnFilter>,
        ) -> Result<datazen_ui_api::TablePage, String> {
            Err("unused".into())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("unused".into())
        }
    }

    impl DesktopAdapter for RestorePort {}

    let reviews = Rc::new(Cell::new(0));
    let submissions = Rc::new(Cell::new(0));
    let mut state = child(
        true,
        RestorePort {
            reviews: reviews.clone(),
            submissions: submissions.clone(),
        },
    );
    state.vm.selected_conn_id = Some("fixture".into());
    select_connection(&mut state, "fixture", Some("isolated"));
    let mut rt = Runtime::new(state, view, (1000.0, 700.0), Env::new(false, 1.0));
    let press_enter = |rt: &mut Runtime<ChildState>, key: &str| {
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        rt.update(|_, tx| tx.focus(key, true));
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    };
    let pick = |rt: &mut Runtime<ChildState>| {
        press_enter(rt, "backup-start-restore");
        assert_eq!(
            rt.file_dialog().map(|(kind, _)| kind),
            Some(rune::FileDialogKind::Open),
            "restore picker after {} submissions, status {:?}",
            submissions.get(),
            rt.state.vm.status_message,
        );
        rt.resolve_file_dialog(Some(PathBuf::from("/tmp/fixture.sql")))
            .unwrap();
    };
    pick(&mut rt);
    press_enter(&mut rt, "confirm-dialog-cancel");
    assert!(rt.state.vm.status_message.is_empty());
    assert_eq!(submissions.get(), 0);
    for expected in [t("backup.restoreSuccess"), "Fixture failed"] {
        pick(&mut rt);
        press_enter(&mut rt, "confirm-dialog-ok");
        assert!(rt.update_if(|state, tx| poll_child(state, 0.0, tx)));
        assert_eq!(rt.state.vm.status_message, expected);
        assert!(rt.state.vm.can_start());
    }
    assert_eq!(reviews.get(), 2);
    assert_eq!(submissions.get(), 2);
}
