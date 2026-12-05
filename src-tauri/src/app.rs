//! 应用的组装：启动引擎、创建窗口与托盘、转发快照。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use bax_engine::diag::{self, DiagConfig, DiagHandle, DiagLevel, DiagSettings, StderrOutput};
use bax_engine::{Engine, EngineConfig, Snapshot, SystemClock, default_data_dir};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::watch;

use crate::{commands, hotkeys, overlay, placement, tray};

/// 快照事件：载荷是完整的 [`Snapshot`]。
pub const SNAPSHOT_EVENT: &str = "bax://snapshot";
/// 外壳状态事件：载荷是 [`AppStatus`]。
pub const APP_STATUS_EVENT: &str = "bax://app";
pub const MAIN_LABEL: &str = "main";

/// 外壳自己的状态。前端的对应定义在 `src/shared/engine.ts`。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    pub update: crate::updater::UpdateStatus,
    /// 系统观测到的显示且未最小化状态；不表示未被其他窗口遮挡。
    pub overlay_visible: bool,
    pub overlay_locked: bool,
    /// 注册失败的快捷键及原因。
    pub hotkey_errors: Vec<String>,
    pub data_dir: String,
    /// 诊断日志目录；不写诊断日志时为空。
    pub diag_dir: String,
    /// 诊断档位被什么锁定（环境变量或启动参数）；没有锁定时为 `None`。
    pub diag_locked_by: Option<String>,
    /// 诊断日志写不了时的原因。
    pub diag_error: Option<String>,
}

#[derive(Debug)]
pub struct AppState {
    pub engine: Engine,
    pub diag: Arc<DiagHandle>,
    status: Mutex<AppStatus>,
}

impl AppState {
    pub fn status(&self) -> AppStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// 修改外壳状态，有变化时通知所有窗口。
    pub fn update_status(&self, app: &AppHandle, change: impl FnOnce(&mut AppStatus)) {
        let changed = match self.status.lock() {
            Ok(mut status) => {
                let before = status.clone();
                change(&mut status);
                (*status != before).then(|| status.clone())
            }
            Err(_) => None,
        };
        if let Some(status) = changed {
            let _ = app.emit(APP_STATUS_EVENT, status);
        }
    }
}

pub fn run() {
    // --hidden：启动时不显示悬浮窗，只有托盘图标（开机自启或调试时用）
    let start_hidden = std::env::args().any(|arg| arg == "--hidden");
    // --verbose：本次运行使用详细诊断档位，不受设置影响
    let verbose = std::env::args().any(|arg| arg == "--verbose");
    let data_dir = default_data_dir();
    let diag = Arc::new(init_diag(data_dir.as_deref(), verbose, start_hidden));
    tracing::info!(hidden = start_hidden, verbose, "BAAA 启动");

    let setup_diag = Arc::clone(&diag);
    let context = tauri::generate_context!();
    let mut builder = tauri::Builder::default();
    if crate::updater::is_configured(context.config()) {
        builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    } else {
        tracing::info!("未配置更新器公钥与源，跳过 tauri-plugin-updater 插件注册");
    }
    let app = builder
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if app.try_state::<AppState>().is_none()
                || args.iter().any(|arg| arg == "--game-started")
            {
                return;
            }
            // 已经在运行时再次启动：打开主窗口
            tracing::info!("再次启动，打开主窗口");
            show_main_window(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(hotkeys::handle)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::check_data_sources,
            commands::get_snapshot,
            commands::get_battle_status,
            crate::updater::check_update,
            crate::updater::set_automatic_updates,
            crate::updater::install_update,
            crate::updater::open_releases,
            commands::get_app_status,
            commands::get_game_autostart,
            commands::set_game_autostart,
            commands::refresh_players,
            commands::pick_log_dir,
            commands::pick_log_files,
            commands::set_log_file,
            commands::set_log_dir,
            commands::set_reminders,
            commands::reserve_reminder_id,
            commands::calibrate,
            commands::set_ui_setting,
            commands::set_ar_scene,
            commands::set_overlay_locked,
            commands::set_overlay_hotspot,
            commands::fit_overlay,
            commands::set_overlay_visible,
            commands::set_overlay_input_focus,
            commands::open_main_window,
            commands::open_batrace_player,
            commands::report_ui_error,
            commands::open_diag_dir,
            commands::export_diag,
            commands::player_detail,
            commands::player_fights,
            commands::maggot_scores,
            commands::strength_ratings,
            commands::lookup_strength,
            commands::unit_preferences,
            commands::radar_distributions,
            commands::sync_player_fights,
            commands::stop_player_fights,
            commands::search_players,
            commands::search_batrace_players,
            commands::cached_badge_profiles,
            commands::save_batrace_player,
            commands::set_player_favorite,
            commands::set_note,
            commands::refresh_player,
            commands::import_history,
            commands::match_history,
            commands::match_report,
            commands::match_destructions,
            commands::match_replay,
            commands::has_match_replay,
            commands::import_replay,
            commands::download_replay,
            commands::replay_scene,
            commands::locate_match_file,
            commands::open_match_report_file,
            commands::reveal_file_location,
            commands::fetch_report,
            commands::get_air_status,
            commands::dismiss_enemy_air_timer,
            commands::get_overlay_cover,
            commands::search_unit_specs,
            commands::list_specializations,
            commands::get_unit_spec,
            commands::compute_mutual_spotting,
            commands::get_own_deck_brief,
            commands::get_threat_brief,
            commands::get_deck_health,
            commands::generate_opener_plan,
            commands::get_ranked_reminder_presets,
        ])
        .setup(move |app| {
            let data_dir = data_dir.ok_or("无法确定数据目录")?;
            let updates = crate::updater::Updates::new(app.handle(), &data_dir);
            let update = updates.status();
            app.manage(updates);
            let config = EngineConfig::new(&data_dir);
            // 引擎需要在异步运行时里启动；Tauri 自带的就是 tokio
            let engine = match tauri::async_runtime::block_on(async {
                Engine::start(config, Arc::new(SystemClock))
            }) {
                Ok(engine) => engine,
                #[cfg(windows)]
                Err(
                    e @ bax_engine::EngineError::Store(bax_store::StoreError::SchemaTooNew {
                        ..
                    }),
                ) if update.can_install => {
                    crate::updater::recover(app.handle().clone(), e.to_string());
                    return Ok(());
                }
                Err(e) => return Err(e.into()),
            };
            let snapshots = engine.subscribe();
            let ui = engine.snapshot().ui.clone();
            apply_diag_setting(&setup_diag, &ui);
            app.manage(AppState {
                engine,
                status: Mutex::new(AppStatus {
                    update,
                    data_dir: data_dir.display().to_string(),
                    diag_dir: setup_diag
                        .dir()
                        .map(|d| d.display().to_string())
                        .unwrap_or_default(),
                    diag_locked_by: locked_by(&setup_diag, verbose),
                    diag_error: setup_diag.file_error(),
                    ..AppStatus::default()
                }),
                diag: setup_diag,
            });
            app.manage(placement::WindowMemory::load(&data_dir));
            app.manage(hotkeys::HotkeyState::default());
            app.manage(commands::UiErrorLimiter::default());
            app.manage(crate::air::AirState::default());
            app.manage(crate::battle::Latest::default());

            let handle = app.handle();
            crate::updater::start(handle.clone());
            #[cfg(windows)]
            start_game_lifecycle(handle.clone(), &data_dir);
            overlay::create(handle, &ui, !start_hidden)?;
            crate::ar::runtime::start(handle);
            tray::create(handle)?;
            hotkeys::apply(handle, &ui);
            forward_snapshots(handle.clone(), snapshots);
            crate::battle::start(handle.clone());
            crate::air::start(handle.clone());
            Ok(())
        })
        .build(context);

    let app = match app {
        Ok(app) => app,
        Err(err) => {
            tracing::error!(error = %err, "BAAA 启动失败");
            diag.flush();
            std::process::exit(1);
        }
    };
    app.run(move |app, event| match event {
        RunEvent::ExitRequested { api, code, .. } => {
            // 关主窗口时保留托盘；托盘退出和随游戏退出都走显式退出流程。
            if code.is_none() {
                api.prevent_exit();
            } else if app.try_state::<placement::WindowMemory>().is_some() {
                placement::flush(app);
            }
        }
        RunEvent::Exit => {
            tracing::info!("BAAA 退出");
            diag.flush();
        }
        _ => {}
    });
}

/// 诊断日志写到数据目录下的 `diag\`；开发版同时写到标准错误（ADR-0007）。
fn init_diag(data_dir: Option<&Path>, verbose: bool, hidden: bool) -> DiagHandle {
    let mut config = DiagConfig::new("baaa-app");
    config.file_dir = data_dir.map(diag::diag_dir);
    config.stderr = if cfg!(debug_assertions) {
        StderrOutput::FollowLevel
    } else {
        StderrOutput::Off
    };
    if verbose {
        config.level = DiagLevel::Verbose;
        config.level_forced = true;
    } else if let Some(dir) = data_dir {
        config.level = diag::saved_level(dir);
    }
    let webview = tauri::webview_version().unwrap_or_else(|err| format!("未知（{err}）"));
    config.extra = vec![
        ("WebView2".to_owned(), webview),
        (
            "数据目录".to_owned(),
            data_dir.map_or_else(|| "未知".to_owned(), |d| d.display().to_string()),
        ),
        (
            "启动参数".to_owned(),
            match (hidden, verbose) {
                (false, false) => "无".to_owned(),
                _ => [(hidden, "--hidden"), (verbose, "--verbose")]
                    .iter()
                    .filter(|(on, _)| *on)
                    .map(|(_, flag)| *flag)
                    .collect::<Vec<_>>()
                    .join(" "),
            },
        ),
    ];
    diag::init(config)
}

fn locked_by(diag: &DiagHandle, verbose: bool) -> Option<String> {
    if diag.locked()
        && let Some(directives) = diag.env_directives()
    {
        return Some(format!("环境变量 {}={directives}", diag::ENV_VAR));
    }
    verbose.then(|| "启动参数 --verbose".to_owned())
}

/// 按界面设置 `ui.diag` 切换诊断档位。档位被锁定时不变。
fn apply_diag_setting(diag: &DiagHandle, ui: &BTreeMap<String, serde_json::Value>) {
    let settings: DiagSettings = ui
        .get(diag::SETTINGS_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    diag.set_level(settings.level);
}

/// 把引擎的每份快照转发给所有窗口，并处理提醒、快捷键与诊断档位变化。
fn forward_snapshots(app: AppHandle, mut snapshots: watch::Receiver<Arc<Snapshot>>) {
    let (mut last_alert, mut last_ui) = {
        let first = snapshots.borrow_and_update();
        (first.alert.as_ref().map_or(0, |a| a.seq), first.ui.clone())
    };
    tauri::async_runtime::spawn(async move {
        while snapshots.changed().await.is_ok() {
            let snapshot = snapshots.borrow_and_update().clone();
            if snapshot.ui.get(diag::SETTINGS_KEY) != last_ui.get(diag::SETTINGS_KEY) {
                let state = app.state::<AppState>();
                apply_diag_setting(&state.diag, &snapshot.ui);
                state.update_status(&app, |status| {
                    status.diag_dir = state
                        .diag
                        .dir()
                        .map(|dir| dir.display().to_string())
                        .unwrap_or_default();
                    status.diag_error = state.diag.file_error();
                });
            }
            if let Err(err) = app.emit(SNAPSHOT_EVENT, &*snapshot) {
                tracing::warn!(error = %err, "转发快照失败");
            }
            if let Some(alert) = &snapshot.alert
                && alert.seq > last_alert
            {
                last_alert = alert.seq;
                tracing::info!(rule_id = alert.rule_id, "提醒触发");
                overlay::on_alert(&app, &snapshot.ui);
            }
            if snapshot.ui != last_ui {
                crate::ar::runtime::settings_changed(&app, &snapshot.ui);
                if snapshot.ui.get(hotkeys::SETTINGS_KEY) != last_ui.get(hotkeys::SETTINGS_KEY)
                    || crate::ar::runtime::opted_in(&snapshot.ui)
                        != crate::ar::runtime::opted_in(&last_ui)
                {
                    hotkeys::apply(&app, &snapshot.ui);
                }
                last_ui = snapshot.ui.clone();
            }
        }
    });
}

#[cfg(windows)]
fn start_game_lifecycle(app: AppHandle, dir: &Path) {
    use crate::game_watch::{GAME_STARTED, POLL, Registration};
    if let Err(error) = Registration::new(dir).and_then(|registration| {
        if registration.enabled()? {
            registration.launch_watcher()?;
        }
        Ok(())
    }) {
        tracing::warn!(%error, "无法恢复游戏启动监听");
    }
    let mut observed_game = std::env::args().any(|arg| arg == GAME_STARTED);
    tauri::async_runtime::spawn(async move {
        loop {
            let state = app.state::<AppState>();
            let snapshot = state.engine.snapshot();
            let replay_id = snapshot
                .replay
                .as_ref()
                .filter(|_| snapshot.log.selected_file.is_none())
                .map(|r| r.match_id);
            let enabled = snapshot
                .ui
                .get("ui.gameLifecycle")
                .and_then(|v| v.get("exitWithGame"))
                .and_then(|v| v.as_bool())
                == Some(true);
            if !enabled && replay_id.is_none() {
                observed_game = false;
            } else if let Ok(running) = crate::win32::running_apps() {
                if !running.game
                    && let Some(id) = replay_id
                {
                    let _ = state.engine.game_stopped_during_replay(id).await;
                }
                if enabled && observed_game && !running.game {
                    tracing::info!("游戏已退出，关闭 BAAA");
                    crate::updater::quit(&app);
                    return;
                }
                observed_game = enabled && running.game;
            }
            tokio::time::sleep(POLL).await;
        }
    });
}

/// 打开主窗口；已经打开时把它带到前台。
pub fn show_main_window(app: &AppHandle) {
    // 单例与托盘回调是同步的。让它们先返回，WebView2 才能完成窗口创建。
    static OPENING: Mutex<()> = Mutex::new(());
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _opening = OPENING.lock().expect("打开主窗口");
        open_or_focus_main(&app);
    });
}

fn open_or_focus_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    tracing::info!("打开主窗口");
    let built = WebviewWindowBuilder::new(app, MAIN_LABEL, WebviewUrl::App("index.html".into()))
        .title("BAAA")
        .inner_size(1120.0, 720.0)
        .min_inner_size(800.0, 480.0)
        .visible(false)
        .build()
        .and_then(|window| {
            placement::attach(&window, || Ok(()));
            window.show()?;
            window.set_focus()
        });
    if let Err(err) = built {
        tracing::error!(error = %err, "无法打开主窗口");
    }
}

/// 在资源管理器里打开目录，或者打开所在目录并选中文件。
pub fn reveal_in_explorer(path: &Path, select: bool) -> std::io::Result<()> {
    let mut command = std::process::Command::new("explorer.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // explorer 自己解析参数，路径要整体加引号，不能交给标准库按常规规则转义
        if select {
            command.raw_arg(format!("/select,\"{}\"", path.display()));
        } else {
            command.raw_arg(format!("\"{}\"", path.display()));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = select;
        command.arg(path);
    }
    // explorer 的退出码不表示成败，不等它
    command.spawn().map(|_| ())
}
