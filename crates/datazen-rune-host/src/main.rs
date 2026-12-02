//! The live native host: the shared Rune UI over real use cases. The demo
//! process (`datazen-rune`) keeps the in-memory world; this one reads and
//! writes real files and opens real driver sessions — N2 the connection
//! store, N3 the sqlite session and the live catalog, the data paths on the
//! same adapter seam.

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
    #[cfg(all(feature = "native-query-regex", target_os = "linux", target_arch = "x86_64", target_pointer_width = "64"))]
    if std::env::args_os().nth(1).is_some_and(|arg| arg == datazen_regex_worker::WORKER_ARG) {
        // Before logging, opening user data, constructing a driver or starting Rune.
        use std::process::Termination;
        std::process::exit(if datazen_regex_worker::worker_main().report() == std::process::ExitCode::SUCCESS { 0 } else { 1 });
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

    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--generate-mcp-token") {
        if std::env::args_os().len() != 2 {
            eprintln!("Usage: datazen-native --generate-mcp-token");
            std::process::exit(1);
        }
        let path = datazen_rune_host::default_connections_path();
        let data_dir = path.parent().filter(|path| !path.as_os_str().is_empty())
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
    let archive = match datazen_rune_host::profile_archive::ProfileArchive::enter(&path) {
        Ok(archive) => archive,
        Err(_) => {
            eprintln!("Could not open the application profile. Close any other DataZen Native process using this profile and try again.");
            std::process::exit(1);
        }
    };
    let data_dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    if !datazen_rune_host::logging::init(data_dir) {
        eprintln!("Could not initialize native console diagnostics.");
    }
    datazen_rune_host::logging::opening_profile();
    let repository = std::sync::Arc::new(
        datazen_rune_host::FileConnectionRepository::for_startup(&path),
    );
    // T9: the app is constructed, not run — the tray installs over the
    // handle between the two. A busless desktop logs the absence and the
    // window interface continues.
    let adapter = datazen_rune_host::LiveAdapter::with_file_repository(repository, data_dir)
        .with_profile_archive(archive);
    let _mcp_listener = match adapter.start_native_mcp() {
        Ok(listener) => listener,
        Err(message) => {
            tracing::warn!(target: "datazen_native_host", message, "Native MCP HTTP listener could not start");
            None
        }
    };
    let app = datazen_ui::app_with_adapter(Box::new(adapter));
    datazen_rune_host::logging::start_gui(datazen_rune_host::tray::install(app.handle()));
    app.run();
}
