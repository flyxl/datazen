//! GUI and headless MCP process entry points (`run_mcp_stdio`, `run`).
//!
//! `generate_handler!` lives here so registration-contract tests can
//! `include_str!("../bootstrap/run.rs")` and see the full IPC surface.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use tauri::Emitter;
use tauri::Manager;

use crate::commands::AppState;
use crate::store::DesktopRepository;
use crate::{driver_init, mcp, theme, tray, wapps};

#[cfg(target_os = "macos")]
use crate::app_menu::setup_menu;

use super::app_state::{build_app_state, build_gui_app_state};
use super::helpers::{
    build_tracing_env_filter, is_fullscreen_for_monitor, resolve_log_settings, resolve_prompts_dir,
    should_auto_start_embedded_mcp,
};

/// Run as a headless MCP stdio server (invoked with `--mcp`).
pub fn run_mcp_stdio() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create tokio runtime");

    rt.block_on(async {
        let data_dir =
            DesktopRepository::default_app_data_dir().expect("Cannot determine data dir");
        if let Err(e) = mcp::auth::verify_stdio_token(&data_dir) {
            tracing::error!("{e}");
            std::process::exit(1);
        }
        // Backend selection is a **startup-time fact**: `DATAZEN_KEYRING` is read
        // exactly once, here, and the resolved backend is passed down explicitly.
        let key_backend = crate::store::key_backend::resolve_key_backend();
        let store = Arc::new(
            DesktopRepository::init_with_path(&data_dir, key_backend)
                .await
                .expect("Failed to init store"),
        );
        let prompts_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/datazen/resources/prompts");
        let app_state = match build_app_state(store, Some(prompts_dir)).await {
            Ok(s) => s,
            Err(e) => {
                tracing::error!("Failed to initialize AppState: {e}");
                std::process::exit(1);
            }
        };

        let cancel = tokio_util::sync::CancellationToken::new();
        mcp::start_mcp_stdio(Arc::new(app_state), cancel).await;
    });
}

/// Entry point invoked by `main.rs`.
pub fn run() {
    let (open_request, open_error) = match super::open_request::parse_open_connection_args(
        &std::env::args().collect::<Vec<_>>(),
    ) {
        Ok(request) => (request, None),
        Err(error) => (None, Some(error)),
    };
    if let Some(data_dir) = open_request
        .as_ref()
        .and_then(|request| request.data_dir.as_deref())
    {
        // This must happen before logging/store initialization: the desktop
        // store and log directory both resolve DATAZEN_DATA_DIR at startup.
        std::env::set_var("DATAZEN_DATA_DIR", data_dir);
    }

    let (log_level, log_dir) = resolve_log_settings();

    let _ = std::fs::create_dir_all(&log_dir);

    let file_appender = tracing_appender::rolling::daily(&log_dir, "datazen.log");
    let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);

    use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt};

    let filter = build_tracing_env_filter(&log_level);

    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer())
        .with(fmt::layer().with_writer(non_blocking).with_ansi(false))
        .init();

    if let Some(error) = open_error {
        tracing::warn!(error = %error, "ignoring malformed --datazen-open-* arguments");
    }

    // 静默 E2E：必须早于事件循环。tao 在 `applicationDidFinishLaunching`
    // （`AppState::launched`）里就会 `activateIgnoringOtherApps`，那一次发生在
    // Tauri 的 setup 钩子之前，钩子里再拦已经晚了。
    crate::e2e_quiet::install();

    let surface_bg = theme::surface_bg::SurfaceBgCache::load();
    let builder = tauri::Builder::default()
        .plugin(theme::surface_bg::SurfaceBootPlugin::new(surface_bg))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_os::init());

    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init());

    #[cfg(feature = "webdriver")]
    let builder = builder.plugin(tauri_plugin_webdriver::init());

    // E2E-only dialog-injection state (see commands/dialog.rs). Production
    // builds never manage it — the injection IPCs are compiled out entirely.
    #[cfg(feature = "webdriver")]
    let builder = builder.manage(crate::commands::DialogInjectionQueue::default());

    // Live export cancellation tokens (see commands/export.rs): one
    // registry for the app, keyed by the frontend's per-run `cancelToken`.
    let builder = builder.manage(crate::commands::ExportCancelRegistry::default());

    let builder = driver_init::register_drivers(builder);

    // `datazen://` plugin asset service + deep links (F2). Windows exposes
    // this as `http://datazen./...`; parsing accepts both forms.
    let builder = builder.register_uri_scheme_protocol("datazen", |ctx, request| {
        wapps::protocol::handle_datazen_request(ctx, request)
    });

    let t_builder = Instant::now();
    tracing::info!("[startup] builder created");

    builder
        .setup(move |app| {
            let builder_elapsed = t_builder.elapsed();
            let t_setup = Instant::now();
            tracing::info!("[startup] setup begin (builder took {:?})", builder_elapsed);

            let handle = app.handle().clone();

            // 形态中立的驱动事件出口：桌面形态把驱动产出的事件转成 Tauri 事件
            // 发给前端。装在这里（启动期最前处）是因为 sink 的选择是**运行时**
            // 决定 —— 宿主启动时才知道自己有哪些驱动事件出口可用。
            //
            // 时机语义与改造前一致：sink 装好之前到达的事件按驱动自己的策略
            // 处理（Redis Pub/Sub 是静默丢弃，不缓存、不补发）。
            crate::platform::event_sink::install_driver_event_sinks(&handle);

            let t0 = Instant::now();
            let prompts_dir = resolve_prompts_dir(handle.path().resource_dir().ok());
            let app_state =
                tauri::async_runtime::block_on(build_gui_app_state(&handle, prompts_dir))?;
            tracing::info!("[startup]   block_on total: {:?}", t0.elapsed());

            std::thread::spawn(|| {
                let mut sys = sysinfo::System::new();
                sys.refresh_memory();
                tracing::info!(
                    used_mib = sys.used_memory() / 1024 / 1024,
                    total_mib = sys.total_memory() / 1024 / 1024,
                    "Host memory snapshot"
                );
            });

            app_state.set_app_handle(handle.clone());
            app.manage(app_state);
            app.manage(super::open_dispatch::PendingOpenRequest::default());

            {
                let state = handle.state::<AppState>();
                state.monitor_engine.start(handle.clone());
                state.workflow_scheduler.start(handle.clone());
                tray::sync_tray(&handle);
            }

            // ── Window creation ───────────────────────────────────────────
            // No windows are defined in tauri.conf.json — we create the
            // appropriate one here based on the onboarding state so the two
            // never coexist.
            {
                let state = handle.state::<AppState>();
                let settings = tauri::async_runtime::block_on(state.store.get_settings());
                let needs_onboarding = settings.onboarding.as_ref().map_or(true, |o| !o.completed);

                if needs_onboarding {
                    tracing::info!("onboarding not completed — creating wizard window");
                    if let Some(request) = open_request.clone() {
                        super::open_dispatch::queue_pending_open_request(&handle, request);
                    }
                    if let Err(e) = crate::commands::window::create_onboarding_window(&handle) {
                        tracing::error!(error = %e, "failed to create onboarding window");
                    }
                } else {
                    tracing::info!("onboarding completed — creating main window");
                    match crate::commands::window::create_main_window(&handle) {
                        Ok(main) => {
                            let main_for_deferred = main.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(std::time::Duration::from_millis(500));
                                crate::commands::window::prepare_main_window(&main_for_deferred);
                            });
                            if let Some(request) = open_request.clone() {
                                super::open_dispatch::dispatch(request, main.clone());
                            }
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "failed to create main window");
                        }
                    }
                }
            }

            // Optional embedded MCP: only if user explicitly enabled it in settings (default off).
            {
                let state = handle.state::<AppState>();
                let enabled =
                    tauri::async_runtime::block_on(state.store.get_settings()).mcp_server_enabled;
                if should_auto_start_embedded_mcp(enabled) {
                    if let Err(e) = tauri::async_runtime::block_on(
                        crate::commands::start_embedded_mcp(state.inner()),
                    ) {
                        tracing::warn!(error = %e, "Failed to auto-start embedded MCP Server");
                    }
                }
                let http_enabled =
                    tauri::async_runtime::block_on(state.store.get_settings()).mcp_http_enabled;
                if http_enabled {
                    if let Err(e) = tauri::async_runtime::block_on(crate::commands::start_http_mcp(
                        state.inner(),
                    )) {
                        tracing::warn!(error = %e, "Failed to auto-start MCP HTTP listener");
                    }
                }

                let client_configs = tauri::async_runtime::block_on(state.store.get_settings())
                    .mcp_client_servers
                    .into_iter()
                    .filter(|c| c.enabled)
                    .collect::<Vec<_>>();
                for config in client_configs {
                    let app_state = state.inner().clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) =
                            crate::commands::mcp_client_connect_impl(&app_state, config.clone())
                                .await
                        {
                            tracing::warn!(
                                error = %e,
                                server_id = %config.id,
                                "Failed to auto-connect external MCP client on startup"
                            );
                            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                            if let Err(retry_err) =
                                crate::commands::mcp_client_connect_impl(&app_state, config).await
                            {
                                tracing::warn!(
                                    error = %retry_err,
                                    "External MCP client startup retry also failed"
                                );
                            }
                        }
                    });
                }
            }

            #[cfg(target_os = "macos")]
            {
                let t_settings = Instant::now();
                let initial_settings =
                    tauri::async_runtime::block_on(handle.state::<AppState>().store.get_settings());
                tracing::info!("[startup]   get_settings: {:?}", t_settings.elapsed());
                let t_menu = Instant::now();
                setup_menu(
                    &handle,
                    &initial_settings.theme.mode,
                    &initial_settings.language,
                )?;
                tracing::info!("[startup]   build menu: {:?}", t_menu.elapsed());
            }

            tracing::info!("[startup] setup complete: {:?}", t_setup.elapsed());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            crate::platform::session_commands::get_platform_identity,
            crate::platform::session_commands::runtime_observability_snapshot,
            crate::platform::session_commands::issue_submission_token,
            crate::platform::session_commands::open_session,
            crate::platform::session_commands::get_session,
            crate::platform::session_commands::execute_in_session,
            crate::platform::session_commands::execute_at_target,
            crate::platform::session_commands::set_session_context,
            crate::platform::session_commands::close_session,
            crate::platform::session_commands::attach_session,
            crate::platform::session_commands::detach_session,
            crate::platform::session_commands::get_execution,
            crate::platform::session_commands::cancel_execution,
            crate::platform::session_commands::subscribe_events,
            crate::platform::session_commands::stop_event_subscription,
            crate::platform::session_commands::read_artifact,
            crate::platform::artifact_export::export_artifact,
            crate::platform::session_commands::list_connections,
            crate::platform::session_commands::create_connection,
            crate::platform::session_commands::update_connection,
            crate::platform::session_commands::disable_connection,
            // ── 连接、会话与库 ──
            crate::commands::close_database,
            crate::commands::connect,
            crate::commands::connect_dedicated,
            crate::commands::delete_connection,
            crate::commands::disconnect,
            crate::commands::duplicate_connection,
            crate::commands::get_available_drivers,
            crate::commands::get_connection_info,
            crate::commands::get_connections,
            crate::commands::get_open_databases,
            crate::commands::ping_connection,
            crate::commands::release_connection,
            crate::commands::reorder_connections,
            crate::commands::save_connection,
            crate::commands::test_connection,
            // ── 隧道（SSH / HTTP 代理 / WebSocket） ──
            crate::commands::delete_tunnel,
            crate::commands::get_tunnel,
            crate::commands::get_tunnel_summaries,
            crate::commands::get_tunnel_usage,
            crate::commands::get_tunnels,
            crate::commands::save_tunnel,
            crate::commands::test_tunnel,
            // ── 连接配置、设置、日志与路径 ──
            crate::commands::export_connections,
            crate::commands::get_app_executable_path,
            crate::commands::get_groups,
            crate::commands::get_log_path,
            crate::commands::get_settings,
            // Form-split F4: host-track settings pair (renamed from the legacy
            // flat `get_settings`/`save_settings`; the neutral names above now
            // serve the kernel shared-settings contract).
            crate::commands::get_host_settings,
            crate::commands::save_host_settings,
            crate::commands::import_connections_at_path,
            crate::commands::import_connections_preview,
            crate::commands::import_connections_with_dialog,
            crate::commands::open_known_dir,
            crate::commands::open_path,
            crate::commands::save_groups,
            crate::commands::save_settings,
            // ── 连接导入与应用数据归档 ──
            crate::commands::detect_connection_import_path,
            crate::commands::export_app_data,
            crate::commands::import_app_data,
            crate::commands::pick_import_file,
            crate::commands::import_connections_from_app,
            crate::commands::restart_app,
            crate::commands::save_encryption_key_with_dialog,
            // ── Schema 元数据 ──
            crate::commands::get_privileges,
            crate::commands::get_table_data,
            crate::commands::preview_table_read_sql,
            crate::commands::estimate_table_rows,
            crate::commands::resolve_foreign_key_targets,
            crate::commands::list_inbound_foreign_keys,
            crate::commands::search_table_values,
            crate::commands::commit_query_result_cell,
            // ── 命名视图（保存的筛选视图） ──
            crate::commands::list_named_views,
            crate::commands::save_named_view,
            crate::commands::delete_named_view,
            // ── 表结构编辑 ──
            // ── 行数据读写 ──
            crate::commands::commit_pending_changes,
            crate::commands::preview_pending_changes,
            // ── 查询、事务、历史与收藏 ──
            crate::commands::add_favorite_query,
            crate::commands::begin_session_transaction,
            crate::commands::cancel_query,
            crate::commands::clear_query_history,
            crate::commands::delete_query_history,
            crate::commands::save_sql_file,
            crate::commands::commit_session_transaction,
            crate::commands::delete_favorite_query,
            crate::commands::execute_query,
            crate::commands::get_favorite_queries,
            crate::commands::get_favorites_root,
            crate::commands::get_query_history_page,
            crate::commands::refresh_favorites,
            crate::commands::rollback_session_transaction,
            crate::commands::session_transaction_status,
            // ── 查询结果网格的可写回判定 ──
            crate::commands::preview_result_cell_change,
            crate::commands::resolve_result_origin,
            // ── 查询历史维护 ──
            crate::commands::purge_history,
            crate::commands::get_migration_run,
            crate::commands::list_migration_runs,
            // ── 驱动命令网关 ──
            crate::commands::execute_driver_command,
            crate::commands::execute_driver_command_stream,
            crate::commands::get_connection_commands,
            crate::commands::get_driver_commands,
            // ── 导出 ──
            crate::commands::export_tables_stream,
            crate::commands::cancel_export_tables,
            // ── 备份 ──
            crate::commands::backup_database,
            // ── 恢复 ──
            crate::commands::restore_sql_file,
            crate::commands::pick_restore_sql_file,
            crate::commands::discard_restore_sql_file_pick,
            // ── 文件对话框 ──
            crate::commands::abort_save,
            crate::commands::append_save_text,
            crate::commands::begin_save_with_dialog,
            crate::commands::finish_save,
            crate::commands::open_base64_with_dialog,
            crate::commands::open_text_with_dialog,
            crate::commands::save_base64_with_dialog,
            crate::commands::save_text_with_dialog,
            // ── 剪贴板 ──
            crate::commands::read_clipboard,
            crate::commands::write_clipboard,
            crate::commands::write_clipboard_html,
            // ── MCP ──
            crate::commands::mcp_client_call_tool,
            crate::commands::mcp_client_connect,
            crate::commands::mcp_client_disconnect,
            crate::commands::mcp_client_list,
            crate::commands::mcp_client_tools,
            crate::commands::mcp_get_status,
            crate::commands::mcp_http_disable,
            crate::commands::mcp_http_enable,
            crate::commands::mcp_http_regenerate_token,
            crate::commands::mcp_http_reload,
            crate::commands::mcp_http_status,
            crate::commands::mcp_cancel_all_approvals,
            crate::commands::mcp_cancel_approval,
            crate::commands::mcp_list_all_tools,
            crate::commands::mcp_list_audit_log,
            crate::commands::mcp_reload,
            crate::commands::mcp_respond_approval,
            crate::commands::mcp_start_stdio,
            crate::commands::mcp_stop,
            // ── AI：对话 ──
            crate::commands::ai_chat,
            // ── AI：生成与诊断 ──
            crate::commands::ai_analyze_explain,
            crate::commands::ai_analyze_queries,
            crate::commands::ai_diagnose_connection,
            crate::commands::ai_diagnose_error,
            crate::commands::ai_generate_schema_doc,
            crate::commands::ai_generate_sql,
            crate::commands::ai_parse_filter,
            // ── AI：Provider 配置 ──
            crate::commands::ai_delete_config,
            crate::commands::ai_fetch_remote_models,
            crate::commands::ai_get_config,
            crate::commands::ai_get_providers,
            crate::commands::ai_get_settings_config,
            crate::commands::ai_save_config,
            crate::commands::ai_save_settings_config,
            crate::commands::ai_set_active_profile,
            crate::commands::ai_validate_config,
            // ── AI：记忆 ──
            crate::commands::ai_memory_clear,
            crate::commands::ai_memory_confirm,
            crate::commands::ai_memory_correction_candidate,
            crate::commands::ai_memory_create,
            crate::commands::ai_memory_delete,
            crate::commands::ai_memory_export,
            crate::commands::ai_memory_extract_candidates,
            crate::commands::ai_memory_list,
            crate::commands::ai_org_memory_list,
            crate::commands::ai_memory_mark_stale,
            crate::commands::ai_memory_reject,
            crate::commands::ai_memory_search,
            crate::commands::ai_memory_stats,
            crate::commands::ai_memory_update,
            // ── AI：Skills ──
            crate::commands::ai_list_skills,
            // ── AI：会话 ──
            crate::commands::ai_sessions_delete,
            crate::commands::ai_sessions_export,
            crate::commands::ai_sessions_get,
            crate::commands::ai_sessions_list,
            crate::commands::ai_sessions_upsert,
            // ── AI：连接笔记 ──
            crate::commands::ai_connection_context_counts,
            crate::commands::ai_connection_notes_get,
            crate::commands::ai_connection_notes_set,
            // ── AI：取消 ──
            crate::commands::ai_cancel,
            crate::commands::ai_propose_write,
            crate::commands::ai_apply_write,
            crate::commands::propose_write,
            crate::commands::apply_write,
            crate::commands::ai_deny_write,
            crate::commands::ai_list_write_audit,
            crate::commands::ai_grant_editor_session,
            crate::commands::ai_revoke_editor_grant,
            crate::commands::ai_touch_editor_grant,
            // ── Prompt 模板 ──
            crate::commands::prompt_list,
            crate::commands::prompt_remove_override,
            crate::commands::prompt_set_override,
            // ── Prompt 上下文文件 ──
            crate::commands::context_get_dir,
            crate::commands::context_list_files,
            crate::commands::context_read_files,
            // ── Workflow ──
            crate::commands::workflow_delete,
            crate::commands::workflow_execute,
            crate::commands::workflow_get,
            crate::commands::workflow_get_dir,
            crate::commands::workflow_get_yaml,
            crate::commands::workflow_history_clear,
            crate::commands::workflow_history_get,
            crate::commands::workflow_history_list,
            crate::commands::workflow_list,
            crate::commands::workflow_reload,
            crate::commands::workflow_save,
            crate::commands::workflow_save_yaml,
            // ── Dashboard ──
            crate::commands::create_widget_from_sql,
            crate::commands::create_widget_from_workflow,
            crate::commands::delete_dashboard,
            crate::commands::export_dashboard_with_dialog,
            crate::commands::find_dashboard_workflow_refs,
            crate::commands::get_dashboard,
            crate::commands::get_widget_run,
            crate::commands::import_dashboard_with_dialog,
            crate::commands::list_dashboards,
            crate::commands::list_widget_runs,
            crate::commands::run_dashboard_widget,
            #[cfg(feature = "webdriver")]
            crate::commands::webdriver_monitor_evidence,
            crate::commands::authorize_monitor_widget_schedule,
            crate::commands::revoke_monitor_widget_schedule,
            crate::commands::get_monitor_widget_schedule_grant,
            crate::commands::save_dashboard,
            crate::commands::set_dashboard_refresh_paused,
            crate::commands::update_hidden_widget_sql,
            // ── Workspace Apps ──
            crate::commands::get_wapp_manifest,
            crate::commands::execute_wapp_driver_command,
            crate::commands::wapp_session,
            crate::commands::inspect_wapp_package_with_dialog,
            crate::commands::install_wapp,
            crate::commands::list_wapps,
            crate::commands::read_wapp_file,
            crate::commands::remove_wapp,
            crate::commands::set_wapp_enabled,
            crate::commands::wapp_audit_log,
            crate::commands::wapp_storage_get,
            crate::commands::wapp_storage_remove,
            crate::commands::wapp_storage_set,
            // ── 语言包 ──
            crate::commands::list_language_packs,
            crate::commands::read_language_pack_messages,
            crate::commands::inspect_language_pack_file_with_dialog,
            crate::commands::install_language_pack,
            crate::commands::remove_language_pack,
            // ── 数据同步 ──
            crate::commands::apply_data_sync,
            crate::commands::cancel_data_sync,
            crate::commands::check_sync_conflicts,
            crate::commands::classify_data_sync_pair,
            crate::commands::compare_data_sync,
            crate::commands::delete_sync_task,
            crate::commands::execute_data_sync,
            crate::commands::generate_data_sync_sql,
            crate::commands::get_data_sync_job,
            crate::commands::get_data_sync_job_details,
            crate::commands::get_data_sync_job_preview,
            crate::commands::list_data_sync_jobs,
            crate::commands::start_data_sync_apply_job,
            crate::commands::start_data_sync_prepare_job,
            crate::commands::verify_data_sync_recovery,
            crate::commands::get_sync_tasks,
            crate::commands::inspect_data_sync,
            crate::commands::revalidate_data_sync,
            crate::commands::save_sync_task_direct,
            // ── 数据传输 ──
            crate::commands::apply_data_transfer_job,
            crate::commands::cancel_data_transfer,
            crate::commands::classify_transfer_pair,
            crate::commands::execute_data_transfer,
            // Job 读侧：`apply_data_transfer_job` 在受理即返回 jobId，
            // 这两个命令是同一个 id 的读取入口（前端 client 的 getJob/listJobs
            // 经桌面 transport 映射到这两个 snake_case 名字）。
            crate::commands::get_job,
            crate::commands::get_transfer_job_details,
            crate::commands::list_jobs,
            crate::commands::inspect_data_transfer,
            crate::commands::inspect_sql_file_transfer,
            crate::commands::pick_data_transfer_sql_file,
            crate::commands::prepare_data_transfer_job,
            crate::commands::preview_data_transfer,
            crate::commands::delete_transfer_profile,
            crate::commands::get_transfer_profiles,
            crate::commands::save_transfer_profile,
            // This post-commit acknowledgement-loss seam is intentionally
            // absent from release builds and from non-webdriver builds.
            #[cfg(all(debug_assertions, feature = "webdriver"))]
            crate::commands::arm_data_transfer_test_commit_ack_loss,
            #[cfg(all(debug_assertions, feature = "webdriver"))]
            crate::commands::reset_data_transfer_test_commit_ack_loss,
            // ── 结构比对 ──
            crate::commands::cancel_schema_diff_deploy,
            crate::commands::compare_table_schemas,
            crate::commands::delete_schema_diff_profile,
            crate::commands::execute_schema_diff_deploy,
            crate::commands::get_schema_diff_profiles,
            crate::commands::schema_diff::job::desktop::get_schema_diff_job_details,
            crate::commands::schema_diff::job::desktop::list_schema_diff_jobs,
            crate::commands::prepare_schema_diff_plan,
            crate::commands::schema_diff::job::desktop::verify_schema_diff_job_recovery,
            crate::commands::schema_diff::unified_plan::prepare_schema_unified_plan,
            crate::commands::save_schema_diff_profile,
            crate::commands::get_data_sync_comparison_page,
            crate::commands::get_sync_profiles,
            crate::commands::save_sync_profile,
            crate::commands::delete_sync_profile,
            // ── 主题 ──
            crate::commands::set_surface_background,
            // ── 子窗口与引导 ──
            crate::commands::create_sub_window,
            crate::commands::onboarding_complete,
            // ── 样例库 ──
            crate::commands::seed_sample_db,
            // ── E2E 专用：对话框注入（各自带 cfg 门） ──
            #[cfg(feature = "webdriver")]
            crate::commands::test_inject_dialog_result,
            #[cfg(feature = "webdriver")]
            crate::commands::test_reset_dialog_queue,
            #[cfg(feature = "webdriver")]
            crate::commands::set_data_sync_test_commit_fault,
            // ── 应用菜单 ──
            crate::app_menu::rebuild_menu,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    if crate::commands::window::main_close_blocked_by_child_windows(
                        window.app_handle().webview_windows().keys().cloned(),
                    ) {
                        api.prevent_close();
                        let _ = window.minimize();
                        return;
                    }
                    if tray::should_close_to_tray(window.app_handle()) {
                        api.prevent_close();
                        // macOS: hide so the Dock icon remains; Reopen restores MainWindow.
                        // Windows/Linux: minimize so the taskbar entry can restore MainWindow.
                        #[cfg(target_os = "macos")]
                        {
                            let _ = window.hide();
                        }
                        #[cfg(not(target_os = "macos"))]
                        {
                            let _ = window.minimize();
                        }
                    }
                }
            }
            #[cfg(target_os = "macos")]
            if let tauri::WindowEvent::Resized(_) = event {
                let win = window.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    let is_fs = win.is_fullscreen().unwrap_or_else(|_| {
                        if let (Ok(cur_size), Ok(Some(monitor))) =
                            (win.inner_size(), win.current_monitor())
                        {
                            let mon = monitor.size();
                            is_fullscreen_for_monitor(
                                cur_size.width,
                                cur_size.height,
                                mon.width,
                                mon.height,
                            )
                        } else {
                            false
                        }
                    });
                    let _ = win.emit("fullscreen-changed", is_fs);

                    // Re-check after animation fully settles (macOS fullscreen animation is ~400ms)
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    let is_fs_settled = win.is_fullscreen().unwrap_or_else(|_| {
                        if let (Ok(cur_size), Ok(Some(monitor))) =
                            (win.inner_size(), win.current_monitor())
                        {
                            let mon = monitor.size();
                            is_fullscreen_for_monitor(
                                cur_size.width,
                                cur_size.height,
                                mon.width,
                                mon.height,
                            )
                        } else {
                            false
                        }
                    });
                    if is_fs_settled != is_fs {
                        let _ = win.emit("fullscreen-changed", is_fs_settled);
                    }
                });
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            match event {
                tauri::RunEvent::ExitRequested { api, .. } => {
                    if tray::should_prevent_exit(app_handle) {
                        api.prevent_exit();
                        return;
                    }
                    let state = app_handle.state::<AppState>();
                    tauri::async_runtime::block_on(async {
                        state.mcp_client_manager.disconnect_all().await;
                    });
                    // 空闲回收驱动器在此停。它归 runtime 应用层所有，宿主不驱动它，
                    // 但**必须**在退出时停：否则进程收尾时它还在跑 `reclaim_idle`，
                    // 即一边关物理资源一边又在驱逐表上做全表扫描——那正是 §7.5
                    // 「Drop 仅做同步兜底标记并把资源移交 runtime cleanup queue」
                    // 要避免的竞态形状。
                    if let Ok(adapter) = state.platform_require() {
                        adapter.stop_idle_reclaimer();
                    }
                }
                // macOS Dock click (applicationShouldHandleReopen): raise MainWindow.
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { .. } => {
                    tray::focus_main_window(app_handle);
                }
                _ => {}
            }
        });
}
