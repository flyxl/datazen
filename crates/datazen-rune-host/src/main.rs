//! The live native host: the shared Rune UI over real use cases. The demo
//! process (`datazen-rune`) keeps the in-memory world; this one reads and
//! writes real files and opens real driver sessions — N2 the connection
//! store, N3 the sqlite session and the live catalog, the data paths on the
//! same adapter seam.

#[cfg(target_os = "linux")]
mod native_mcp_stdio;
#[cfg(target_os = "linux")]
mod startup_file_logging;

use std::collections::BTreeMap;
use std::io::{self, IsTerminal};

fn replace_saved_passwords() -> Result<(), &'static str> {
    if std::env::args_os().len() != 2 || io::stdin().is_terminal() {
        return Err("Pipe a JSON object mapping connection IDs to new passwords into --replace-saved-passwords.");
    }
    let invalid = "Expected one JSON object mapping existing connection IDs to nonempty passwords.";
    let replacements: BTreeMap<String, String> =
        serde_json::from_reader(io::stdin().lock()).map_err(|_| invalid)?;
    if replacements.is_empty()
        || replacements
            .iter()
            .any(|(id, value)| id.is_empty() || value.is_empty())
    {
        return Err(invalid);
    }

    let path = datazen_rune_host::default_connections_path();
    let _lock = datazen_rune_host::profile_archive::lock_profile(&path)
        .map_err(|_| "Could not lock the application profile.")?;
    let repository = datazen_rune_host::FileConnectionRepository::open(&path)
        .map_err(|_| "Could not open the connection store.")?;
    repository.replace_saved_passwords(&replacements).map_err(|_| {
        "Could not replace saved passwords. Check the connection IDs, store permissions and encryption key."
    })
}

fn main() {
    #[cfg(target_os = "linux")]
    if let Some(enable) = std::env::args_os()
        .nth(1)
        .and_then(|arg| match arg.to_str() {
            Some("--enable-mcp-server") => Some(true),
            Some("--disable-mcp-server") => Some(false),
            _ => None,
        })
    {
        if std::env::args_os().len() != 2
            || datazen_rune_host::native_mcp_consent::configure(enable).is_err()
        {
            eprintln!(
                "Could not change MCP launch permission for the verified default local profile."
            );
            std::process::exit(2);
        }
        return;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--mcp-server")
    {
        if std::env::args_os().len() != 2 || io::stdin().is_terminal() || io::stdout().is_terminal()
        {
            eprintln!("Launch --mcp-server from a local MCP client with piped stdin and stdout.");
            std::process::exit(2);
        }
        #[cfg(target_os = "linux")]
        if !datazen_rune_host::native_mcp_consent::allowed() {
            eprintln!("MCP launch permission is off or unavailable for this local profile.");
            std::process::exit(3);
        }
        #[cfg(not(target_os = "linux"))]
        {
            eprintln!("This platform does not support Native MCP launch permission.");
            std::process::exit(3);
        }
        #[cfg(target_os = "linux")]
        if native_mcp_stdio::serve(io::stdin().lock(), io::stdout().lock()).is_err() {
            std::process::exit(1);
        }
        return;
    }
    #[cfg(all(
        feature = "native-query-regex",
        target_os = "linux",
        target_arch = "x86_64",
        target_pointer_width = "64"
    ))]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == datazen_regex_worker::WORKER_ARG)
    {
        // Before logging, opening user data, constructing a driver or starting Rune.
        use std::process::Termination;
        std::process::exit(
            if datazen_regex_worker::worker_main().report() == std::process::ExitCode::SUCCESS {
                0
            } else {
                1
            },
        );
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--replace-saved-passwords")
    {
        if let Err(message) = replace_saved_passwords() {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return;
    }

    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--generate-mcp-token")
    {
        if std::env::args_os().len() != 2 {
            eprintln!("Usage: datazen-native --generate-mcp-token");
            std::process::exit(1);
        }
        let path = datazen_rune_host::default_connections_path();
        let data_dir = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        match datazen_rune_host::native_mcp::generate_token(data_dir) {
            Ok(token) => println!("{token}"),
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        }
        return;
    }

    #[cfg(feature = "redis-e2e-fixture")]
    {
        let mut fixture_args = std::env::args().skip(1);
        if fixture_args.next().as_deref() == Some("--redis-driver-fixture") {
            datazen_driver_redis::e2e_fixture::run_cli(fixture_args);
            return;
        }
    }

    let path = datazen_rune_host::default_connections_path();
    let data_dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let first_run = datazen_rune_host::onboarding_sample::Fresh::inspect(data_dir);
    #[cfg(target_os = "macos")]
    let established_gui = first_run.is_none() && path.is_file() && !rune::is_headless();
    #[cfg(not(target_os = "macos"))]
    let established_gui = false;
    if !datazen_rune_host::logging::init(data_dir, established_gui) {
        eprintln!("Could not initialize native console diagnostics.");
    }
    datazen_rune_host::logging::opening_profile();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(fresh) = first_run {
        let root = data_dir.to_owned();
        #[cfg(target_os = "macos")]
        let wapps_dir = data_dir.join("wapps");
        let store_path = path.clone();
        let ai_draft = std::rc::Rc::new(std::cell::RefCell::new(
            None::<datazen_ui_api::AiModelProfile>,
        ));
        let ai_review = ai_draft.clone();
        let fresh = std::rc::Rc::new(std::cell::RefCell::new(fresh));
        let seed_fresh = fresh.clone();
        use datazen_rune_host::onboarding_sample::{ImportPreview, ManualSqlite};
        use datazen_ui::app::native_onboarding::{Choice, ImportPorts, PickedImport};
        datazen_ui::app::native_onboarding::first_run(
            move || {
                let mut fresh = seed_fresh.borrow_mut();
                let (parent, root) = fresh.prepare_connection_parent().map_err(|_| ())?;
                let sample = datazen_rune_host::onboarding_sample::PreparedSample::prepare(parent, root).map_err(|_| ())?;
                let path = sample.database_path().into_os_string().into_string().map_err(|_| ())?;
                Ok((path, std::sync::Arc::new(sample)))
            },
            ImportPorts {
                // The T346 `ImportAtPath` effect: the kernel parse gate plus
                // the read-only database test, one shot (the deferred-commit
                // import's whole verification).
                verify: |path, password| {
                    let (preview, verified) = ImportPreview::verify(&path, &password).map_err(|_| ())?;
                    let name = preview.name.clone();
                    let format = preview.format();
                    Ok(PickedImport { name, format, token: std::sync::Arc::new((preview, verified)) })
                },
            },
            |request| match request {
                datazen_ui::app::native_onboarding::CatalogRequest::Local(action) =>
                    datazen_rune_host::onboarding_sample::begin_local_model_action(action),
                datazen_ui::app::native_onboarding::CatalogRequest::OfficialOpenAi { api_key, validate } =>
                    datazen_rune_host::onboarding_sample::begin_openai_catalog(api_key, validate),
            },
            |name, path| {
                let manual = datazen_rune_host::onboarding_sample::ManualSqlite::probe(name, path).map_err(|_| ())?;
                Ok(std::sync::Arc::new(manual))
            },
            // S2 retains draft credentials in memory only. Final Open publishes
            // the default model through the encrypted Settings store.
            move |profile| {
                ai_review.replace(Some(profile));
                Ok(())
            },
            // T306's pre-check: the kernel's known-config detection, with the
            // detected path (the import step's data-path default).
            |source| datazen_rune_host::onboarding_sample::detect_import_source_path(source),
            move |version, choice, ai_configured| {
                let ai = if ai_configured { Some(ai_draft.borrow().as_ref().ok_or(())?.clone()) } else { None };
                let mut fresh = fresh.borrow_mut();
                if !matches!(&choice, Choice::Skip) {
                    let (parent, root) = fresh.prepare_connection_parent().map_err(|_| ())?;
                    let committed = match choice {
                        Choice::Sample(proof) => proof.downcast_ref::<datazen_rune_host::onboarding_sample::PreparedSample>().ok_or(())?.commit_with_ai(parent, root, version, ai),
                        Choice::Manual(proof) => proof.downcast_ref::<datazen_rune_host::onboarding_sample::ManualSqlite>().ok_or(())?.publish_with_ai(parent, root, version, ai),
                        Choice::Import(proof) => {
                            let (preview, verified) = proof.downcast_ref::<(ImportPreview, ManualSqlite)>().ok_or(())?;
                            preview.publish_with_ai(verified, parent, root, version, ai)
                        }
                        Choice::Skip => unreachable!(),
                    }.map_err(|_| ())?;
                    if !committed.parent_synced {
                        eprintln!("The onboarding profile was published, but syncing its parent directory failed.");
                    }
                    Ok(Some(committed.connection_id))
                } else if let Some(ai) = ai {
                    let (parent, root) = fresh.prepare_connection_parent().map_err(|_| ())?;
                    datazen_rune_host::onboarding_sample::finish_with_ai(parent, root, version, ai).map(|()| None).map_err(|_| ())
                } else {
                    fresh.finish(version).map(|()| None).map_err(|_| ())
                }
            },
            move || {
                let path = store_path;
                let archive = enter_profile(&path);
                let repository = std::sync::Arc::new(datazen_rune_host::FileConnectionRepository::for_startup(&path));
                let adapter = datazen_rune_host::LiveAdapter::with_file_repository(repository, &root)
                    .with_profile_archive(archive).with_native_mcp_listener();
                #[cfg(target_os = "macos")]
                let page_host = if rune::is_headless() {
                    None
                } else {
                    match datazen_rune_host::wapp_pages::NativeWappPageHost::with_bridge(
                        wapps_dir,
                        adapter.wapp_bridge_dependencies(),
                    ) {
                        Ok(host) => Some(
                            std::rc::Rc::new(host)
                                as std::rc::Rc<dyn datazen_ui::views::wapp_page_host::WappPageSurfaceHost>,
                        ),
                        Err(error) => {
                            tracing::error!(
                                error = %error,
                                "Native Workspace App page bridge is unavailable after onboarding"
                            );
                            None
                        }
                    }
                };
                #[cfg(not(target_os = "macos"))]
                let page_host = None;
                (Box::new(adapter), page_host)
            },
            |main| {
                let tray_available = !rune::is_headless() && datazen_rune_host::tray::install(main);
                datazen_rune_host::logging::start_gui(tray_available);
            },
        ).run();
        return;
    }
    // T9: the app is constructed, not run — the tray installs over the
    // handle between the two. A busless desktop logs the absence and the
    // window interface continues.
    let archive = enter_profile(&path);
    #[cfg(target_os = "linux")]
    let file_diagnostics = startup_file_logging::before_profile_open(&path, false);
    let repository = std::sync::Arc::new(datazen_rune_host::FileConnectionRepository::for_startup(
        &path,
    ));
    let adapter = datazen_rune_host::LiveAdapter::with_file_repository(repository, data_dir)
        .with_profile_archive(archive)
        .with_native_mcp_listener();
    #[cfg(target_os = "linux")]
    let (adapter, file_diagnostics) = match file_diagnostics {
        Some(original) if original.is_current() => {
            // Settings gets the original pre-open approval; startup may use a
            // descriptor clone, never a re-pin of a new connection store.
            let startup = original.try_clone_current();
            match startup {
                Some(startup) => (adapter.with_startup_diagnostics(original), Some(startup)),
                None => (adapter, None),
            }
        }
        _ => (adapter, None),
    };
    #[cfg(target_os = "macos")]
    let wapp_page_host = if rune::is_headless() {
        None
    } else {
        match datazen_rune_host::wapp_pages::NativeWappPageHost::with_bridge(
            data_dir.join("wapps"),
            adapter.wapp_bridge_dependencies(),
        ) {
            Ok(host) => Some(std::rc::Rc::new(host)),
            Err(error) => {
                tracing::error!(error = %error, "Native Workspace App page bridge is unavailable");
                None
            }
        }
    };
    #[cfg(target_os = "macos")]
    let app = if let Some(host) = wapp_page_host {
        let bind_host = std::rc::Rc::clone(&host);
        let release_host = std::rc::Rc::clone(&host);
        let page_host: std::rc::Rc<dyn datazen_ui::views::wapp_page_host::WappPageSurfaceHost> =
            host;
        datazen_ui::app_with_adapter_and_wapp_page_host(Box::new(adapter), page_host)
            .on_window(move |window| bind_host.attach_window(window.clone()))
            .on_window_released(move |_| release_host.release_window())
    } else {
        datazen_ui::app_with_adapter(Box::new(adapter))
    };
    #[cfg(not(target_os = "macos"))]
    let app = datazen_ui::app_with_adapter(Box::new(adapter));
    #[cfg(target_os = "macos")]
    let app = {
        let handle = app.handle();
        // NSStatusBar needs the AppKit display connection. A headless replay
        // can reach on_ready without creating a native AppKit window.
        app.on_ready(move |window| {
            let tray_available = window
                .with_raw_handle(|_| datazen_rune_host::tray::install(handle.clone()))
                .unwrap_or(false);
            datazen_rune_host::logging::start_gui(tray_available);
        })
    };
    #[cfg(not(target_os = "macos"))]
    datazen_rune_host::logging::start_gui(datazen_rune_host::tray::install(app.handle()));
    #[cfg(target_os = "linux")]
    startup_file_logging::before_event_loop(file_diagnostics);
    app.run();
}

fn enter_profile(
    path: &std::path::Path,
) -> Option<datazen_rune_host::profile_archive::ProfileArchive> {
    match datazen_rune_host::profile_archive::ProfileArchive::enter(path) {
        Ok(archive) => archive,
        Err(_) => {
            eprintln!("Could not open the application profile. Close any other DataZen Native process using this profile and try again.");
            std::process::exit(1);
        }
    }
}
