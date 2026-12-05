//! 签名更新和偏好独立于玩家数据库，正式安装版可在退出时更新。
mod cache;

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use cache::{Cache, Package};
use serde::Serialize;
use tauri::{AppHandle, Manager, Window};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::{Mutex as AsyncMutex, watch};

use crate::app::{AppState, MAIN_LABEL};

const INSTALLER: bool = cfg!(all(
    feature = "installed-updater",
    not(debug_assertions),
    windows
));
const PERIOD: Duration = Duration::from_secs(6 * 3600);
const RETRIES: [u64; 4] = [60, 300, 900, 3600];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current_version: String,
    pub can_install: bool,
    pub build: &'static str,
    pub automatic: bool,
    pub state: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub message: String,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            current_version: env!("CARGO_PKG_VERSION").into(),
            can_install: INSTALLER,
            build: if INSTALLER {
                "安装版"
            } else if cfg!(debug_assertions) {
                "开发版"
            } else {
                "便携版"
            },
            automatic: INSTALLER,
            state: "idle".into(),
            version: None,
            notes: None,
            downloaded: 0,
            total: None,
            message: "尚未检查更新".into(),
        }
    }
}

pub struct Updates {
    cache: Cache,
    configured: bool,
    automatic: watch::Sender<bool>,
    // One owner for a complete check / download / manual install.
    offered: AsyncMutex<Option<Update>>,
    launched: Mutex<bool>,
}

fn updater_pubkey_and_flag(config: &tauri::Config) -> (String, bool) {
    let cfg = config.plugins.0.get("updater");
    let pubkey = cfg
        .and_then(|c| c["pubkey"].as_str())
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let has_endpoints = cfg
        .and_then(|c| c["endpoints"].as_array())
        .is_some_and(|list| {
            list.iter()
                .any(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
        });
    let ok = !pubkey.is_empty() && has_endpoints;
    (pubkey, ok)
}

/// 当前构建的 Tauri 配置是否包含有效的更新器公钥与更新源（未配置时跳过 `tauri-plugin-updater` 注册）。
pub fn is_configured(config: &tauri::Config) -> bool {
    updater_pubkey_and_flag(config).1
}

fn updater_configured(app: &AppHandle) -> (String, bool) {
    updater_pubkey_and_flag(app.config())
}

impl Updates {
    pub fn new(app: &AppHandle, dir: &Path) -> Self {
        let (key, configured) = updater_configured(app);
        let cache = Cache {
            dir: dir.join("updates"),
            product: app.package_info().name.clone(),
            current: app.package_info().version.clone(),
            key,
        };
        let enabled = INSTALLER
            && configured
            && cache.automatic().unwrap_or_else(|e| {
                tracing::warn!(%e, "读取自动更新选项失败");
                false
            });
        Self {
            cache,
            configured,
            automatic: watch::channel(enabled).0,
            offered: AsyncMutex::new(None),
            launched: Mutex::new(false),
        }
    }

    pub fn status(&self) -> UpdateStatus {
        if !self.configured {
            return UpdateStatus {
                can_install: false,
                automatic: false,
                current_version: self.cache.current.to_string(),
                state: "disabled".into(),
                message: "当前构建未配置自动更新源，请从 GitHub Releases 手动更新".into(),
                ..Default::default()
            };
        }
        UpdateStatus {
            automatic: *self.automatic.borrow(),
            current_version: self.cache.current.to_string(),
            ..Default::default()
        }
    }

    fn restore(&self, app: &AppHandle) -> Result<Option<Package>> {
        if !INSTALLER {
            return Ok(None);
        }
        let package = self.cache.manifest()?;
        if let Some(p) = &package {
            self.cache.open_verified(p)?;
            ready(app, p);
        }
        Ok(package)
    }

    async fn check(&self, app: &AppHandle, offered: &mut Option<Update>) -> Result<()> {
        ensure!(
            self.configured,
            "当前构建未配置自动更新源，请从 GitHub Releases 手动更新"
        );
        status(app, "checking", "正在检查更新…");
        let next = app
            .updater_builder()
            .target("windows-x86_64")
            .timeout(Duration::from_secs(20))
            .build()?
            .check()
            .await
            .context("检查更新失败")?;
        *offered = next;
        let Some(update) = offered else {
            if INSTALLER {
                self.cache.forget()?;
            }
            publish(app, |s| {
                s.version = None;
                s.notes = None;
                s.state = "current".into();
                s.message = "当前已是最新版本".into();
            });
            return Ok(());
        };
        update.timeout = Some(Duration::from_secs(300));
        let package = package(update)?;
        if INSTALLER && let Ok(Some(cached)) = self.cache.manifest() {
            if cached.version == package.version && cached.signature == package.signature {
                if self.cache.open_verified(&cached).is_ok() {
                    ready(app, &cached);
                    return Ok(());
                }
            } else if cached.version >= package.version {
                // The stable feed rolled back or replaced a package. Retire the old offer.
                self.cache.forget()?;
            }
        }
        available(app, update);
        if *self.automatic.borrow() {
            self.download(app, update).await?;
        }
        Ok(())
    }

    async fn download(&self, app: &AppHandle, update: &Update) -> Result<Package> {
        let p = package(update)?;
        publish(app, |s| {
            s.state = "downloading".into();
            s.message = "正在下载并验证签名…".into();
            s.downloaded = 0;
            s.total = None;
        });
        let mut downloaded = 0;
        let mut last = Instant::now();
        let bytes = update
            .download(
                |chunk, total| {
                    downloaded += chunk as u64;
                    if last.elapsed() >= Duration::from_millis(200) || total == Some(downloaded) {
                        publish(app, |s| {
                            s.downloaded = downloaded;
                            s.total = total;
                        });
                        last = Instant::now();
                    }
                },
                || {},
            )
            .await
            .context("下载或签名验证失败")?;
        self.cache.stage(&p, &bytes).context("保存更新包失败")?;
        ready(app, &p);
        Ok(p)
    }

    async fn prepare(&self, app: &AppHandle, offered: Option<&Update>) -> Result<Package> {
        let cached = self.cache.manifest().ok().flatten();
        let Some(update) = offered else {
            return cached.context("请先检查更新");
        };
        if let Some(p) = cached
            && p.version.to_string() == update.version
            && p.signature == update.signature
            && self.cache.open_verified(&p).is_ok()
        {
            return Ok(p);
        }
        self.download(app, update).await
    }

    fn launch(&self, app: &AppHandle, p: &Package, restart: bool) -> Result<()> {
        let mut launched = self.launched.lock().expect("更新安装状态");
        ensure!(!*launched, "已启动更新安装程序");
        let (path, _verified_file) = self.cache.open_verified(p)?;
        if restart {
            ensure!(!match_active(app), "请在比赛或回放结束后安装更新");
        } else {
            ensure!(*self.automatic.borrow() && game_closed(), "已暂缓退出更新");
        }
        let mut cmd = std::process::Command::new(path);
        cmd.args(["/S", "/UPDATE"])
            .arg(format!("/BAAAWAITPID={}", std::process::id()));
        if restart {
            let flags: Vec<_> = std::env::args()
                .skip(1)
                .filter(|s| matches!(s.as_str(), "--hidden" | "--game-started" | "--verbose"))
                .collect();
            cmd.arg("/BAAARELAUNCH")
                .env("BAAA_UPDATE_RELAUNCH_FLAGS", flags.join(" "));
        }
        cmd.spawn().context("无法启动更新安装程序")?;
        *launched = true;
        tracing::info!(version = %p.version, restart, "已启动签名安装包");
        Ok(())
    }
}

fn package(update: &Update) -> Result<Package> {
    Ok(Package {
        version: update.version.parse()?,
        notes: update.body.clone(),
        signature: update.signature.clone(),
    })
}

fn publish(app: &AppHandle, change: impl FnOnce(&mut UpdateStatus)) {
    if let Some(state) = app.try_state::<AppState>() {
        state.update_status(app, |s| change(&mut s.update));
    }
}

fn status(app: &AppHandle, state: &str, message: &str) {
    publish(app, |s| {
        s.state = state.into();
        s.message = message.into();
    });
}

fn available(app: &AppHandle, update: &Update) {
    publish(app, |s| {
        s.state = "available".into();
        s.version = Some(update.version.clone());
        s.notes = update.body.clone();
        s.message = format!("发现新版本 {}", update.version);
    });
}

fn ready(app: &AppHandle, p: &Package) {
    publish(app, |s| {
        s.state = "ready".into();
        s.version = Some(p.version.to_string());
        s.notes.clone_from(&p.notes);
        s.message = format!("BAAA {} 已下载并验证签名", p.version);
    });
}

fn report_error(app: &AppHandle, updates: &Updates, err: anyhow::Error) -> String {
    let message = format!("{err:#}");
    tracing::warn!(%message, "更新操作失败");
    if let Ok(Some(p)) = updates.restore(app) {
        publish(app, |s| {
            s.message = format!("BAAA {} 已缓存。{message}", p.version)
        });
    } else {
        status(app, "error", &message);
    }
    message
}

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let updates = app.state::<Updates>();
        if !updates.configured {
            tracing::info!("未配置更新源与公钥，跳过启动期自动检查");
            return;
        }
        if !INSTALLER {
            let mut offered = updates.offered.lock().await;
            if let Err(e) = updates.check(&app, &mut offered).await {
                report_error(&app, &updates, e);
            }
            return;
        }
        {
            let _operation = updates.offered.lock().await;
            match updates.restore(&app) {
                Ok(None) => {
                    let _ = updates.cache.forget();
                }
                Err(e) => {
                    tracing::warn!(%e, "忽略损坏的更新缓存");
                    let _ = updates.cache.forget();
                }
                Ok(Some(_)) => {}
            }
        }
        let mut setting = updates.automatic.subscribe();
        let mut failures = 0;
        loop {
            if !*setting.borrow_and_update() {
                if setting.changed().await.is_err() {
                    return;
                }
                failures = 0;
                continue;
            }
            let mut offered = updates.offered.lock().await;
            let delay = tokio::select! {
                biased;
                _ = setting.changed() => {
                    if !matches!(updates.restore(&app), Ok(Some(_))) {
                        if let Some(update) = offered.as_ref() { available(&app, update); }
                        else { status(&app, "idle", "尚未检查更新"); }
                    }
                    Duration::ZERO
                }
                result = updates.check(&app, &mut offered) => match result {
                    Ok(()) => { failures = 0; PERIOD }
                    Err(e) => {
                        report_error(&app, &updates, e);
                        let seconds = RETRIES[failures];
                        failures = (failures + 1).min(RETRIES.len() - 1);
                        Duration::from_secs(seconds)
                    }
                }
            };
            drop(offered);
            tokio::select! { _ = tokio::time::sleep(delay) => {}, _ = setting.changed() => {} }
        }
    });
}

fn main_only(window: &Window) -> Result<(), String> {
    if window.label() == MAIN_LABEL {
        Ok(())
    } else {
        Err("请在主窗口设置页操作更新".into())
    }
}

#[tauri::command]
pub fn set_automatic_updates(app: AppHandle, window: Window, enabled: bool) -> Result<(), String> {
    main_only(&window)?;
    let updates = app.state::<Updates>();
    if !INSTALLER || !updates.configured {
        return Err("此构建不支持自动安装".into());
    }
    updates
        .cache
        .set_automatic(enabled)
        .map_err(|e| format!("保存更新选项失败：{e}"))?;
    updates.automatic.send_if_modified(|old| {
        let changed = *old != enabled;
        *old = enabled;
        changed
    });
    publish(&app, |s| s.automatic = enabled);
    Ok(())
}

#[tauri::command]
pub async fn check_update(app: AppHandle, window: Window) -> Result<(), String> {
    main_only(&window)?;
    let updates = app.state::<Updates>();
    if !updates.configured {
        status(
            &app,
            "disabled",
            "当前构建未配置自动更新源，请点击“打开发布页”手动获取新版",
        );
        return Ok(());
    }
    let mut offered = updates.offered.try_lock().map_err(|_| "更新操作正在进行")?;
    updates
        .check(&app, &mut offered)
        .await
        .map_err(|e| report_error(&app, &updates, e))
}

fn match_active(app: &AppHandle) -> bool {
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    let s = state.engine.snapshot();
    (s.log.selected_file.is_none() && s.replay.is_some())
        || s.current
            .as_ref()
            .is_some_and(|m| blocks_install(m.phase, m.connection))
}

fn blocks_install(phase: bax_core::Phase, connection: bax_core::Connection) -> bool {
    phase != bax_core::Phase::Ended && connection != bax_core::Connection::Disconnected
}

fn game_closed() -> bool {
    #[cfg(windows)]
    {
        crate::win32::running_apps().is_ok_and(|apps| !apps.game)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

#[tauri::command]
pub async fn install_update(app: AppHandle, window: Window) -> Result<(), String> {
    main_only(&window)?;
    if !INSTALLER {
        return Err("此构建请从发布页手动更新".into());
    }
    if match_active(&app) {
        return Err("请在比赛或回放结束后安装更新".into());
    }
    let updates = app.state::<Updates>();
    if !updates.configured {
        return Err("当前构建未配置自动更新源，请从发布页手动更新".into());
    }
    let offered = updates.offered.try_lock().map_err(|_| "更新操作正在进行")?;
    let result: Result<()> = async {
        // If a refresh failed, the settings page offers the already verified offline package.
        let staged = app.state::<AppState>().status().update.state == "ready";
        let p = updates
            .prepare(&app, if staged { None } else { offered.as_ref() })
            .await?;
        updates.launch(&app, &p, true)?;
        status(&app, "installing", "正在退出 BAAA 并安装更新…");
        app.exit(0);
        Ok(())
    }
    .await;
    result.map_err(|e| report_error(&app, &updates, e))
}

/// 托盘退出和随游戏退出共用此入口。关闭主窗口继续驻留托盘。
pub fn quit(app: &AppHandle) {
    let updates = app.state::<Updates>();
    if INSTALLER && *updates.automatic.borrow() && game_closed() {
        let result: Result<()> = (|| {
            if let Some(p) = updates.cache.manifest()? {
                updates.launch(app, &p, false)?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            tracing::warn!(error = %format!("{e:#}"), "本次退出暂缓更新");
        }
    }
    app.exit(0);
}

#[cfg(windows)]
pub fn recover(app: AppHandle, reason: String) {
    tauri::async_runtime::spawn(async move {
        use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
        let updates = app.state::<Updates>();
        let prompt = || MessageDialog::new().set_title("BAAA 启动恢复");
        let enabled = *updates.automatic.borrow();
        let retry = enabled
            || prompt()
                .set_description(format!("{reason}\n检查并安装更新以重新打开 BAAA？"))
                .set_buttons(MessageButtons::YesNo)
                .show()
                == MessageDialogResult::Yes;
        if retry {
            let result: Result<()> = async {
                ensure!(game_closed(), "请在游戏退出后重新打开 BAAA 以恢复更新");
                let p = if let Ok(Some(p)) = updates.restore(&app) {
                    p
                } else {
                    let mut offered = updates.offered.lock().await;
                    updates.check(&app, &mut offered).await?;
                    let update = offered.as_ref().context("公开更新源尚无更高版本")?;
                    updates.prepare(&app, Some(update)).await?
                };
                updates.launch(&app, &p, true)
            }
            .await;
            if let Err(e) = result {
                tracing::warn!(%e, "启动恢复更新失败");
                prompt().set_description(format!("{reason}\n{e:#}")).show();
            }
        }
        app.exit(0);
    });
}

#[tauri::command]
pub fn open_releases(window: Window) -> Result<(), String> {
    main_only(&window)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32.exe")
            .args([
                "url.dll,FileProtocolHandler",
                "https://github.com/kongtou20070406/BAAA/releases",
            ])
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_waits_for_match_end_or_room_exit() {
        use bax_core::{Connection::*, Phase::*};
        for phase in [WaitingRoom, Loading, Deployment, InBattle] {
            assert!(blocks_install(phase, Connected));
            assert!(blocks_install(phase, Reconnecting));
            assert!(!blocks_install(phase, Disconnected));
        }
        assert!(!blocks_install(Ended, Connected));
    }

    #[test]
    fn updater_config_requires_both_pubkey_and_endpoint() {
        let mut cfg = tauri::Config::default();
        assert!(!is_configured(&cfg));

        cfg.plugins.0.insert(
            "updater".into(),
            serde_json::json!({ "pubkey": "", "endpoints": [] }),
        );
        assert!(!is_configured(&cfg));

        cfg.plugins.0.insert(
            "updater".into(),
            serde_json::json!({
                "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ=",
                "endpoints": ["https://example.com/latest.json"]
            }),
        );
        assert!(is_configured(&cfg));
    }
}
