//! Mac replay for the actual NSWindow close request in the stock shell.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod replay {
    use std::{cell::RefCell, rc::Rc};

    use datazen_ui::{app_with_adapter, AppState};
    use datazen_ui_api::{
        AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter,
        Setting, TablePage, WorkspaceApi, DESKTOP_NOT_IMPLEMENTED,
    };
    use objc2::{msg_send, runtime::AnyObject};
    use rune::{raw_window_handle::RawWindowHandle, Runtime, WindowHandle};

    struct Fixture {
        theme: String,
        running: Option<u32>,
        terminal: Option<u32>,
    }

    datazen_ui_api::default_desktop_ports!(Fixture, except PreferencesPort, QueryPort);

    impl datazen_ui_api::ports::ConnectionPort for Fixture {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::PreferencesPort for Fixture {
        fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
            Ok(vec![Setting::ThemeMode {
                mode: self.theme.clone(),
            }])
        }
    }

    impl datazen_ui_api::ports::QueryPort for Fixture {
        fn supports_native_query_stop(&self) -> bool {
            true
        }

        fn request_native_query_stop(&mut self, generation: u32) -> bool {
            if self.running == Some(generation) {
                self.terminal = self.running.take();
                println!("confirmed-stop");
                true
            } else {
                false
            }
        }
    }

    impl datazen_ui_api::ports::TablePort for Fixture {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            Err(DESKTOP_NOT_IMPLEMENTED.into())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err(DESKTOP_NOT_IMPLEMENTED.into())
        }
    }

    impl DesktopAdapter for Fixture {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            if let AdapterJob::RunQuery { generation, .. } = job {
                self.running = Some(generation);
                true
            } else {
                false
            }
        }

        fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
            self.terminal
                .take()
                .map(|generation| AdapterDelivery::QueryTerminal { generation })
                .into_iter()
                .collect()
        }
    }

    fn macos_close(window: &WindowHandle) {
        window
            .with_raw_handle(|handle| {
                let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
                    panic!("AppKit window required")
                };
                // SAFETY: the on-frame callback runs on the UI thread and the
                // view and its window are borrowed only for the raw-handle call.
                unsafe {
                    let view: &AnyObject = raw.ns_view.cast().as_ref();
                    let window: *mut AnyObject = msg_send![view, window];
                    assert!(!window.is_null());
                    let _: () = msg_send![window, performClose: std::ptr::null_mut::<AnyObject>()];
                }
            })
            .expect("live native window");
    }

    fn visible(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .iter()
            .any(|el| !el.exiting && el.key.as_deref() == Some(key))
    }

    pub(super) fn run() {
        let theme = std::env::args().nth(1).unwrap_or_else(|| "light".into());
        assert!(matches!(theme.as_str(), "light" | "dark"));
        let app = app_with_adapter(Box::new(Fixture {
            theme,
            running: None,
            terminal: None,
        }));
        let handle = app.handle();
        let main_window = Rc::new(RefCell::new(None));
        let record_window = Rc::clone(&main_window);
        let result = Rc::new(RefCell::new(0));
        let stage = Rc::clone(&result);
        let start = handle.clone();
        app.on_ready(move |window| {
            record_window.replace(Some(window.clone()));
            start.update(|state, _| {
                state
                    .workspace
                    .connect("local")
                    .expect("demo SQL connection");
                state
                    .open_query_tab("Native close replay")
                    .expect("query tab");
                state.sql.insert("SELECT 1");
                state.run_query();
            });
        })
        .on_frame_drawn(move |rt| {
            let current = *stage.borrow();
            let Some(window) = main_window.borrow().as_ref().cloned() else {
                return;
            };
            let prompt = visible(rt, "running-close-dialog");
            let loading = visible(rt, "query-loading");
            match (current, prompt, loading) {
                (0, false, true) => {
                    stage.replace(1);
                    macos_close(&window);
                }
                (1, true, true) => {
                    stage.replace(2);
                    handle.update(|state, _| state.answer_running_execution_close(false));
                }
                (2, false, true) => {
                    println!("declined-still-running");
                    stage.replace(3);
                    macos_close(&window);
                }
                (3, true, true) => {
                    stage.replace(4);
                    handle.update(|state, _| state.answer_running_execution_close(true));
                }
                _ => {}
            }
        })
        .run();
        assert_eq!(
            *result.borrow(),
            4,
            "the actual window closes after both decisions"
        );
    }
}

#[cfg(target_os = "macos")]
fn main() {
    replay::run();
}
