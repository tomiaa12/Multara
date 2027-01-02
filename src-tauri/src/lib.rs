#[macro_use]
pub mod i18n;
pub mod agent_memory;
pub mod project_memory;
pub mod app_locale;
pub mod automation;
pub mod builtin_agents;
pub mod builtin_skills;
pub mod canvas;
pub mod canvas_bridge;
pub mod canvas_cli;
pub mod catalog;
pub mod channel;
pub mod cli;
pub mod cli_catalog;
mod cli_history;
pub mod code_index;
pub mod codex_session;
pub mod commands;
pub mod conversation;
pub mod ctl;
pub mod cursor_mcp_state;
pub mod database;
pub mod device;
pub mod device_hub;
pub mod diag;
pub mod diff_state_db;
pub mod executor;
pub mod explorer_fs;
pub mod extension;
pub mod files;
pub mod gateway_proxy;
pub mod git;
pub mod git_merge;
pub mod hook_runtime;
pub mod http_client;
pub mod inbox_browser;
pub mod lsp;
pub mod mcp_app;
pub mod mcp_launch;
pub mod mcp_oauth;
pub mod mcp_probe;
pub mod mcp_tools_cache;
pub mod mcp_vars;
pub mod merge_flow;
pub mod models;
pub mod native_pick;
pub mod net;
pub mod ops;
pub mod plan;
pub mod plan_prompts;
pub mod portable;
pub mod process;
pub mod project_skills;
pub mod protocol;
pub mod raw_session;
pub mod remote;
pub mod resources;
pub mod runtime;
pub mod runtime_accounts;
pub mod runtime_brief;
pub mod runtime_models;
pub mod runtime_procs;
pub mod runtime_usage;
pub mod session;
pub mod session_ctl;
pub mod session_export;
pub mod snapshot;
pub mod snapshot_db;
pub mod browser_cli;
pub mod surface_cli;
pub mod surface_ctl;
pub mod terminal;
pub mod terminal_cli;
pub mod terminal_ctl;
mod testing;
pub mod text_search;
pub mod ui_host;
mod ui_state;
pub mod usage;
pub mod warm_pool;
pub mod webhook;
pub mod workflow;
pub mod workspace;

#[cfg(target_os = "macos")]
mod macos_menu;

#[cfg(windows)]
mod win_resize;
#[cfg(windows)]
pub mod win_shutdown;
#[cfg(windows)]
mod win_taskbar_icon;

use channel::feishu_send::{list_feishu_contacts, resend_feishu_send};
use commands::{
    acknowledge_task_review, add_workspace, agent_system_context, archive_inbox_item,
    authorize_mcp, bootstrap, cancel_delegation, check_git_executable, checkout_gaps,
    collect_source_files, collect_workspace_typings, compact_chat_session, configure_runtime,
    convert_prompt_to_skill, create_chat_session, create_project, create_skill, create_task,
    create_workspace_directory, create_workspace_file, delete_agent, delete_automation,
    delete_custom_runtime, delete_file_baseline, delete_inbox_item, delete_mcp, delete_project,
    delete_skill, delete_snapshots_from, delete_squad, delete_task, delete_workspace_entry,
    detach_workspace, detect_runtimes, dictation_environment, export_catalog, fork_chat_session,
    generate_branch_name, generate_chat_session_title, generate_git_commit_message, generate_skill,
    get_cursor_http1_for_agent, get_custom_runtime, get_mcp, get_mcp_inputs, get_mcp_json,
    get_run_statistics, get_snapshot_content, get_turn_snapshots, git_abort_workspace_merge,
    git_blame_file, git_blame_line, git_commit_files, git_commit_multiple, git_commit_workspace,
    git_compare_refs_workspace, git_discard_files, git_fetch_workspace, git_graph_commit_action,
    git_head_file, git_index_file, git_log_workspace, git_merge_workspace_branch,
    git_pull_workspace, git_push_workspace, git_remove_files, git_rename_workspace_branch,
    git_repair_worktree_runtime, git_revision_file, git_set_branch_upstream, git_stage_contents,
    git_stage_files, git_stage_repository, git_switch_workspace_branch, git_sync_workspace,
    import_catalog, import_skill_from_folder, import_skill_from_url, install_mcp,
    list_active_merge_sessions, list_active_runs, list_agent_memory, list_agent_runs,
    list_agents_and_squads, list_automation_runs, list_chat_messages, list_external_directory,
    list_mcp_tool_cache, list_message_queue, list_project_git_status, list_projects_and_workspaces,
    list_prompt_files, list_quick_open_files, list_resource_sources, list_runtime_models,
    list_runtimes, list_session_delegations, list_skill_directory, list_task_inbox_surfaces,
    list_task_runs, list_webhook_deliveries, list_workspace_directory, list_workspace_tree,
    load_active_diff_data, load_attachment_preview, load_session_diff_data, mark_inbox_all_read,
    mark_inbox_read, mark_inbox_unread, open_external_url, open_message_attachment, plan_action,
    probe_mcp, probe_runtime_command, read_agent_memory, read_external_file,
    read_session_scratch_file, read_skill_file, read_workspace_file, receive_automation_webhook,
    rename_workspace_entry, resolve_permission, reveal_resource, reveal_workspace_path,
    run_automation, save_agent, save_automation, save_custom_runtime, save_file_baseline, save_mcp,
    save_mcp_inputs, save_message_queue, save_pasted_attachment, save_settings, save_squad,
    scan_resources, scan_workspace_candidates, schedule_mcp_tools_refresh, search_catalog,
    search_workspace, send_message, set_automation_enabled, set_cursor_http1_for_agent,
    set_mcp_enabled, set_message_feedback, set_project_archived, set_session_default_mode,
    set_skill_enabled, set_task_archived, sign_out_mcp, skill_file_count, stop_run,
    sync_app_locale, terminal_clipboard_text, terminal_close, terminal_command_names,
    terminal_free_port, terminal_list_open, terminal_open, terminal_profiles, terminal_publish,
    terminal_read_screen, terminal_resize, terminal_resolve_paths, terminal_services,
    terminal_write, test_runtime_connection, transfer_resource, trigger_automation_event,
    truncate_session_from_message, update_chat_session_target, update_chat_session_title,
    update_chunk_state, update_project, update_task, update_task_meta, update_task_status,
    upsert_inbox_item, workspace_directory_sizes, write_agent_memory, write_skill_file,
    write_workspace_file,
};
use std::sync::mpsc::{sync_channel, RecvTimeoutError};
use std::time::Duration;
use tauri::{Manager, WindowEvent};
use tauri_plugin_window_state::{AppHandleExt, StateFlags, WindowExt};

const RESTORED_WINDOW_FLAGS: StateFlags = StateFlags::from_bits_truncate(
    StateFlags::SIZE.bits()
        | StateFlags::POSITION.bits()
        | StateFlags::MAXIMIZED.bits()
        | StateFlags::FULLSCREEN.bits(),
);

fn system_prefers_light() -> bool {
    #[cfg(target_os = "macos")]
    {
        // AppleInterfaceStyle=Dark 表示深色；键不存在则为浅色。
        return !std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("Dark"));
    }
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        return RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .ok()
            .and_then(|key| key.get_value::<u32, _>("AppsUseLightTheme").ok())
            .map(|value| value == 1)
            .unwrap_or(false);
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

fn resolve_startup_theme(setting: &str) -> &'static str {
    match setting {
        "light" => "light",
        "dark" => "dark",
        _ => {
            if system_prefers_light() {
                "light"
            } else {
                "dark"
            }
        }
    }
}

fn startup_window_color(resolved: &str) -> tauri::window::Color {
    // 与 tokens.css / index.html 启动底色一致
    if resolved == "light" {
        tauri::window::Color(0xff, 0xff, 0xff, 0xff)
    } else {
        tauri::window::Color(0x14, 0x14, 0x16, 0xff)
    }
}

fn browser_dev_mode() -> bool {
    matches!(
        std::env::var("MULTARA_BROWSER_DEV").as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE")
    )
}

fn reveal_main_window(app: &tauri::App, theme_setting: Option<&str>) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };

    if let Some(setting) = theme_setting {
        let setting = match setting {
            "light" | "dark" | "system" => setting,
            _ => "dark",
        };
        let resolved = resolve_startup_theme(setting);
        let _ = window.set_background_color(Some(startup_window_color(resolved)));
        // 尽早写入页面主题，避免 localStorage 尚未有缓存时按系统色猜错。
        let script = format!(
            r#"(function(){{try{{localStorage.setItem("multara.theme","{setting}");document.documentElement.dataset.theme="{resolved}";}}catch(e){{}}}})();"#
        );
        let _ = window.eval(&script);
    }

    #[cfg(windows)]
    {
        window.set_decorations(false)?;
        let _ = window.set_shadow(true);
    }

    // 浏览器 DEV：隐藏窗口，只当 invoke worker；UI 在 Chrome 里用。
    if browser_dev_mode() {
        let _ = window.set_skip_taskbar(true);
        let _ = window.hide();
        eprintln!("Multara browser-dev: 主窗口已隐藏，请打开 http://localhost:1420/");
        return Ok(());
    }

    // 只在这里恢复一次。插件 on_window_ready 若再 restore，会在 macOS
    // maximize()/zoom 动画中途再次 set_size + maximize，表现为白窗从左上角
    // 放大到一半又重来几次（新系统上更明显）。
    let _ = window.restore_state(RESTORED_WINDOW_FLAGS);
    persist_main_window_state(&window);
    #[cfg(target_os = "macos")]
    {
        // tao queues NSWindow.zoom on the main queue, but show() is synchronous.
        // Keep the window hidden until that queued restore has run.
        dispatch2::DispatchQueue::main().exec_async(move || {
            if let Err(error) = window.show() {
                eprintln!("无法显示主窗口: {error}");
                return;
            }
            let _ = window.set_focus();
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.show()?;
        #[cfg(windows)]
        win_taskbar_icon::apply(&window);
        #[cfg(windows)]
        win_resize::hold_webview_until_resize_ends(&window);
        let _ = window.set_focus();
    }
    Ok(())
}

#[tauri::command]
fn open_devtools(window: tauri::WebviewWindow) {
    #[cfg(debug_assertions)]
    window.open_devtools();
    #[cfg(not(debug_assertions))]
    let _ = window;
}

/// dev 热重载可能跳过 Exit，移动或缩放停止后也要保存位置。
fn persist_main_window_state(window: &tauri::WebviewWindow) {
    let app = window.app_handle().clone();
    let timer_app = app.clone();
    let (changed, changes) = sync_channel(1);
    std::thread::spawn(move || {
        while changes.recv().is_ok() {
            loop {
                match changes.recv_timeout(Duration::from_millis(400)) {
                    Ok(()) => continue,
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => break,
                }
            }
            // 插件持有缓存锁时会同步查询窗口。后台线程只能计时，否则 Windows
            // 主线程处理 Moved/Resized 时等同一把锁，双方会互相等待。
            let app = timer_app.clone();
            let _ = timer_app.run_on_main_thread(move || {
                let _ = app.save_window_state(RESTORED_WINDOW_FLAGS);
            });
        }
    });
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
            // 已有待处理事件时合并，窗口线程永不等待计时线程。
            let _ = changed.try_send(());
        }
        WindowEvent::CloseRequested { .. } => {
            let _ = app.save_window_state(RESTORED_WINDOW_FLAGS);
        }
        _ => {}
    });
}

pub fn run() {
    #[cfg(windows)]
    win_shutdown::install();

    let builder = tauri::Builder::default()
        // 第二个实例会打开同一个数据库并重复跑轮询、自动化和 webhook，必须最先注册。
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // 浏览器 DEV 的隐藏 worker 不要被二次启动亮出来。
            if browser_dev_mode() {
                return;
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(RESTORED_WINDOW_FLAGS)
                // 由 reveal_main_window 在 show 前统一恢复，避免与插件初始 restore 叠两次 zoom。
                .skip_initial_state("main")
                .build(),
        );

    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(macos_menu::app_menu)
        .on_menu_event(|app, event| {
            macos_menu::handle_menu_event(app, event.id().as_ref());
        });

    builder
        .setup(|app| {
            // 先开库读主题，再 show 窗口，避免原生底色先闪深色再切浅色。
            let state = database::open(app.handle()).map_err(|error| {
                let message =
                    format!("无法打开 Multara 数据库（数据目录可能无权限或文件已损坏）：{error}");
                eprintln!("{message}");
                message
            })?;
            let startup_theme = state.lock_db().ok().map(|db| {
                app_locale::refresh_from_db(&db);
                let _ = extension::example::ensure(&db);
                commands::setting_value(&db, "theme", "dark")
            });
            reveal_main_window(app, startup_theme.as_deref())?;
            #[cfg(target_os = "macos")]
            app.set_menu(macos_menu::app_menu(app.handle())?)?;
            if let Ok(data_dir) = app.handle().path().app_data_dir() {
                app.manage(mcp_tools_cache::McpToolsCache::load(
                    data_dir.join("mcp-tools-cache.json"),
                ));
                // 每次启动运行前执行器都会再 ensure_shim，这里只是预热，不阻塞窗口。
                std::thread::spawn(move || {
                    cli::ensure_shim(&data_dir);
                });
            }
            app.manage(state);
            if let Ok(data_dir) = app.handle().path().app_data_dir() {
                runtime_procs::prepare(&data_dir);
            }
            app.manage(canvas::CanvasHost::default());
            app.manage(mcp_app::McpAppHost::default());
            mcp_app::start_reaper(app.handle().clone());
            ctl::start(app.handle().clone());
            canvas::start_reaper(app.handle().clone());
            automation::start(app.handle().clone());
            webhook::start(app.handle().clone());
            executor::start_poller(app.handle().clone());
            channel::supervisor::start(app.handle().clone());
            channel::outbound::recover_pending(app.handle());
            workflow::runtime::start(app.handle());
            remote::start(app.handle());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            open_devtools,
            bootstrap,
            extension::commands::list_extensions,
            extension::commands::preview_extension,
            extension::commands::commit_extension,
            extension::commands::set_extension_enabled,
            extension::commands::uninstall_extension,
            extension::commands::fork_extension,
            extension::commands::extension_views,
            extension::commands::scaffold_extension,
            extension::commands::restore_example_extension,
            sync_app_locale,
            ui_state::load_ui_state,
            ui_state::save_ui_state,
            workflow::commands::list_workflows,
            workflow::commands::get_workflow,
            workflow::commands::create_workflow,
            workflow::commands::update_workflow_meta,
            workflow::commands::set_workflow_enabled,
            workflow::commands::save_workflow_draft,
            workflow::commands::validate_workflow,
            workflow::commands::publish_workflow,
            workflow::commands::delete_workflow,
            workflow::commands::duplicate_workflow,
            workflow::commands::export_workflow,
            workflow::commands::import_workflow,
            workflow::commands::list_node_templates,
            workflow::commands::save_node_template,
            workflow::commands::delete_node_template,
            workflow::commands::list_workflow_templates,
            workflow::commands::reset_workflow_examples,
            workflow::commands::workflow_render_preview,
            workflow::commands::start_workflow_run,
            workflow::commands::list_workflow_runs,
            workflow::commands::get_workflow_run,
            workflow::commands::get_workflow_node_values,
            workflow::commands::get_workflow_node_log,
            workflow::commands::list_workflow_events,
            workflow::commands::cancel_workflow_run,
            workflow::commands::retry_workflow_node,
            workflow::commands::skip_workflow_node,
            workflow::commands::confirm_workflow_node,
            workflow::commands::workflow_outcome,
            workflow::commands::set_workflow_tasks,
            workflow::commands::list_workflow_directory,
            workflow::commands::read_workflow_file,
            workflow::commands::delete_workflow_run,
            workflow::commands::list_workflow_secrets,
            workflow::commands::set_workflow_secret,
            workflow::commands::delete_workflow_secret,
            list_task_inbox_surfaces,
            list_agents_and_squads,
            list_projects_and_workspaces,
            list_active_merge_sessions,
            create_project,
            update_project,
            create_task,
            delete_project,
            set_project_archived,
            channel::commands::list_channel_installations,
            channel::commands::save_channel_installation,
            channel::commands::delete_channel_installation,
            channel::commands::set_channel_enabled,
            channel::commands::test_channel_installation,
            channel::commands::list_channel_allowed_users,
            channel::commands::list_channel_groups,
            channel::commands::refresh_channel_groups,
            channel::commands::remove_channel_group,
            channel::commands::set_channel_group_note,
            channel::commands::set_channel_group_target,
            channel::commands::set_channel_group_grant,
            channel::commands::remove_channel_allowed_user,
            channel::commands::rotate_channel_pairing_code,
            channel::commands::set_channel_user_note,
            channel::commands::set_channel_user_target,
            channel::commands::set_channel_user_grant,
            channel::commands::set_channel_defaults,
            channel::commands::set_channel_pairing_required,
            channel::commands::set_channel_group_enabled,
            channel::commands::begin_weixin_login,
            channel::commands::poll_weixin_login,
            channel::commands::submit_weixin_verify_code,
            channel::commands::begin_feishu_personal,
            channel::commands::poll_feishu_personal,
            merge_flow::git_merge_preview,
            merge_flow::git_merge_into_branch,
            merge_flow::git_finish_merge_session,
            merge_flow::git_pull_merge_session,
            merge_flow::git_abort_merge_session,
            merge_flow::git_leave_merge_session,
            detach_workspace,
            add_workspace,
            scan_workspace_candidates,
            list_workspace_tree,
            list_quick_open_files,
            collect_source_files,
            collect_workspace_typings,
            canvas::list_canvas_instances,
            canvas::ensure_canvas_hosted,
            canvas::canvas_hosted_url,
            canvas::set_canvas_pinned,
            canvas::list_project_canvases,
            canvas::set_canvas_visible,
            canvas::open_registered_canvas,
            canvas::close_canvas,
            canvas::get_canvas_context,
            canvas::resolve_ui_outbound,
            mcp_app::mcp_app_resolve,
            mcp_app::mcp_app_call,
            lsp::lsp_start,
            lsp::lsp_send,
            lsp::lsp_stop,
            search_workspace,
            terminal_list_open,
            terminal_open,
            terminal_read_screen,
            device::list_host_devices,
            device::list_device_hosts,
            device::add_device_host,
            device::remove_device_host,
            device::device_power,
            device::device_screenshot,
            testing::test_step,
            testing::test_data,
            testing::test_advice,
            testing::test_drive,
            testing::test_drive_busy,
            testing::test_findings,
            testing::test_report,
            testing::test_recording,
            testing::test_shots,
            testing::test_lease,
            testing::test_busy,
            testing::test_environment,
            testing::test_readiness,
            testing::test_install,
            testing::test_install_cancel,
            testing::test_reveal,
            testing::test_process,
            testing::test_stop,
            testing::test_detect,
            device::write_user_file,
            device::device_input,
            device::device_ui,
            device::device_action,
            device_hub::device_hub_base,
            device_hub::device_hub_forget,
            device_hub::device_hub_http,
            terminal_profiles,
            terminal_free_port,
            terminal_resolve_paths,
            terminal_clipboard_text,
            terminal_command_names,
            terminal_write,
            terminal_resize,
            terminal_close,
            terminal_publish,
            terminal_services,
            list_workspace_directory,
            list_external_directory,
            native_pick::select_files_or_folders,
            read_workspace_file,
            read_external_file,
            read_session_scratch_file,
            write_workspace_file,
            create_workspace_file,
            create_workspace_directory,
            rename_workspace_entry,
            delete_workspace_entry,
            reveal_workspace_path,
            explorer_fs::explorer_list_directory,
            explorer_fs::explorer_stat,
            explorer_fs::explorer_delete_entries,
            explorer_fs::explorer_restore_entry,
            explorer_fs::explorer_transfer_entries,
            explorer_fs::explorer_create_entry,
            explorer_fs::explorer_write_file,
            explorer_fs::explorer_git_ignored,
            explorer_fs::explorer_git_remote,
            explorer_fs::explorer_open_external,
            explorer_fs::explorer_absolute_path,
            explorer_fs::explorer_clipboard_write_files,
            explorer_fs::explorer_clipboard_read_files,
            explorer_fs::explorer_watch_workspaces,
            list_project_git_status,
            checkout_gaps,
            workspace_directory_sizes,
            git_remove_files,
            git_stage_files,
            git_stage_contents,
            git_discard_files,
            git_stage_repository,
            generate_branch_name,
            generate_git_commit_message,
            git_commit_workspace,
            git_commit_multiple,
            git_graph_commit_action,
            git_switch_workspace_branch,
            git_rename_workspace_branch,
            git_set_branch_upstream,
            git_merge_workspace_branch,
            git_fetch_workspace,
            git_index_file,
            git_head_file,
            git_blame_file,
            git_blame_line,
            git_revision_file,
            git_log_workspace,
            git_compare_refs_workspace,
            git_commit_files,
            git_pull_workspace,
            git_push_workspace,
            git_repair_worktree_runtime,
            git_sync_workspace,
            git_abort_workspace_merge,
            detect_runtimes,
            list_runtimes,
            configure_runtime,
            get_cursor_http1_for_agent,
            set_cursor_http1_for_agent,
            save_custom_runtime,
            get_custom_runtime,
            delete_custom_runtime,
            probe_runtime_command,
            test_runtime_connection,
            export_catalog,
            import_catalog,
            scan_resources,
            create_skill,
            generate_skill,
            import_skill_from_folder,
            import_skill_from_url,
            delete_skill,
            set_skill_enabled,
            list_prompt_files,
            convert_prompt_to_skill,
            list_resource_sources,
            search_catalog,
            reveal_resource,
            authorize_mcp,
            sign_out_mcp,
            save_mcp,
            install_mcp,
            delete_mcp,
            set_mcp_enabled,
            get_mcp,
            get_mcp_json,
            get_mcp_inputs,
            save_mcp_inputs,
            list_mcp_tool_cache,
            schedule_mcp_tools_refresh,
            probe_mcp,
            list_skill_directory,
            read_agent_memory,
            read_skill_file,
            write_agent_memory,
            write_skill_file,
            skill_file_count,
            transfer_resource,
            commands::skill_action_previews,
            save_agent,
            delete_agent,
            save_squad,
            delete_squad,
            delete_task,
            save_automation,
            set_automation_enabled,
            delete_automation,
            run_automation,
            trigger_automation_event,
            receive_automation_webhook,
            list_automation_runs,
            list_webhook_deliveries,
            get_run_statistics,
            save_settings,
            check_git_executable,
            create_chat_session,
            update_chat_session_title,
            generate_chat_session_title,
            update_chat_session_target,
            update_task,
            update_task_meta,
            acknowledge_task_review,
            update_task_status,
            set_task_archived,
            list_active_runs,
            list_agent_memory,
            project_memory::change_project_memory_file,
            project_memory::list_project_memory,
            project_memory::save_project_memory,
            list_agent_runs,
            agent_system_context,
            list_runtime_models,
            runtime_accounts::commands::runtime_account_summaries,
            runtime_accounts::commands::runtime_account_status,
            runtime_accounts::commands::runtime_account_switch,
            runtime_accounts::commands::runtime_account_remove,
            runtime_accounts::commands::runtime_account_rename,
            runtime_accounts::commands::runtime_account_export,
            runtime_accounts::commands::runtime_account_import,
            runtime_accounts::commands::runtime_account_login,
            runtime_usage::commands::probe_runtime_usage,
            runtime_usage::commands::probe_runtime_usages,
            runtime_usage::commands::probe_runtime_account_usage,
            list_task_runs,
            list_chat_messages,
            list_message_queue,
            save_message_queue,
            session_export::export_session_diagnostics,
            session_export::save_diagnostic_file,
            raw_session::list_session_raw_runs,
            raw_session::get_run_raw_detail,
            diag::export_recent_error_log,
            diag::save_log_file,
            upsert_inbox_item,
            mark_inbox_read,
            mark_inbox_unread,
            mark_inbox_all_read,
            archive_inbox_item,
            delete_inbox_item,
            fork_chat_session,
            set_message_feedback,
            compact_chat_session,
            resolve_permission,
            load_attachment_preview,
            open_external_url,
            inbox_browser::inbox_browser_set,
            inbox_browser::inbox_browser_back,
            inbox_browser::inbox_browser_forward,
            inbox_browser::inbox_browser_reload,
            inbox_browser::inbox_browser_destroy,
            inbox_browser::inbox_browser_eval,
            inbox_browser::inbox_browser_console_logs,
            inbox_browser::inbox_browser_screenshot,
            inbox_browser::inbox_browser_freeze_snapshot,
            dictation_environment,
            open_message_attachment,
            save_pasted_attachment,
            send_message,
            list_session_delegations,
            cancel_delegation,
            list_feishu_contacts,
            resend_feishu_send,
            set_session_default_mode,
            plan_action,
            truncate_session_from_message,
            load_session_diff_data,
            load_active_diff_data,
            save_file_baseline,
            delete_file_baseline,
            get_snapshot_content,
            get_turn_snapshots,
            update_chunk_state,
            delete_snapshots_from,
            stop_run,
            remote::commands::remote_host_get_status,
            remote::commands::remote_host_set_enabled,
            remote::commands::remote_host_set_port,
            remote::commands::remote_host_set_network_allowed,
            remote::commands::remote_host_set_allow_other,
            remote::commands::remote_host_connection_log,
            remote::commands::remote_pairing_create,
            remote::commands::remote_pairing_cancel,
            remote::commands::remote_pairing_pending,
            remote::commands::remote_pairing_confirm,
            remote::commands::remote_devices_list,
            remote::commands::remote_device_update,
            remote::commands::remote_device_disconnect,
            remote::commands::remote_device_remove,
            remote::commands::remote_groups_list,
            remote::commands::remote_group_save,
            remote::commands::remote_group_delete,
            remote::commands::remote_host_sync_name,
            remote::commands::remote_approvals_list,
            remote::commands::remote_approval_decide,
            remote::commands::remote_web_get_status,
            remote::commands::remote_web_set_enabled,
            remote::commands::remote_web_set_port,
            remote::commands::remote_web_set_https,
            remote::commands::remote_audit_query,
            remote::commands::remote_publish_profile,
            remote::commands::remote_local_face,
            remote::commands::remote_hosts_list,
            remote::commands::remote_identity,
            remote::commands::remote_host_pair,
            remote::commands::remote_host_update,
            remote::commands::remote_host_remove,
            remote::commands::remote_host_connect,
            remote::commands::remote_host_disconnect,
            remote::commands::remote_invoke
        ])
        .build(tauri::generate_context!())
        .expect("启动 Multara 失败")
        .run(|app, event| {
            if matches!(
                event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                stop_children_once(app);
            }
        });
}

/// 智能体 CLI 在独立进程组里，终端是 PTY 子进程，应用退出时不会自动结束。
/// 进程退出不跑 static 的析构，只能在这里主动停掉。
fn stop_children_once(app: &tauri::AppHandle) {
    static STOPPED: std::sync::Once = std::sync::Once::new();
    STOPPED.call_once(|| {
        executor::shutdown_warm_pool();
        runtime_procs::kill_live();
        let run_ids = app
            .try_state::<database::AppState>()
            .and_then(|state| {
                state
                    .active_runs
                    .lock()
                    .ok()
                    .map(|active| active.keys().cloned().collect::<Vec<_>>())
            })
            .unwrap_or_default();
        for run_id in run_ids {
            let _ = executor::stop(app, &run_id);
        }
        commands::close_open_terminals();
        inbox_browser::destroy(app);
        lsp::stop_all();
    });
}
