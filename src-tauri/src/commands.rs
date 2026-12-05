//! 前端可以调用的命令。参数名在前端写作 camelCase（Tauri 默认转换）。

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bax_core::{MatchId, PlayerId, ReminderPreset, ReminderRule};
use bax_engine::cooldowns::{self, DeckCooldownEstimate, DeckCooldownSource};
use bax_engine::diag::{self, ExportOptions};
use bax_engine::threat_brief::{
    self, DeckHealthAudit, DeckWhitelistCard, OpenerPlan, OpenerPlanSource, SpecOption, ThreatBrief,
};
use bax_engine::unit_catalog::{self, SpottingQuery, SpottingResult, UnitSpec};
use bax_engine::{
    CommandError, HistoryRow, ImportSummary, MatchReportView, PlayerDetail, PlayerHit, Snapshot,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State, Window};

use crate::app::{AppState, AppStatus, reveal_in_explorer, show_main_window};
use crate::overlay;

#[tauri::command]
pub async fn check_data_sources(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    serde_json::to_value(state.engine.check_data_sources().await).map_err(|e| e.to_string())
}

type CommandResult = Result<(), String>;

#[tauri::command]
pub fn get_battle_status(
    state: State<'_, crate::battle::Latest>,
) -> Option<crate::battle::BattleStatus> {
    state.snapshot()
}

/// 命令被拒绝或失败时记一条诊断日志，再把原因交给前端。
fn rejected(command: &'static str) -> impl FnOnce(CommandError) -> String {
    move |err| {
        tracing::info!(command = %command, reason = %err, "命令没有执行");
        err.to_string()
    }
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, AppState>) -> Snapshot {
    (*state.engine.snapshot()).clone()
}

#[tauri::command]
pub fn get_app_status(state: State<'_, AppState>) -> AppStatus {
    state.status()
}

/// 只接受玩家 ID，由外壳组装固定站点地址并交给默认浏览器。
#[tauri::command]
pub fn open_batrace_player(id: PlayerId) -> CommandResult {
    if id.0 == 0 {
        return Err("玩家 ID 无效".to_owned());
    }
    std::process::Command::new("explorer.exe")
        .arg(format!("https://dash.batrace.top/player/{}", id.0))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开 BATrace 玩家页面：{e}"))
}

#[tauri::command]
pub async fn player_fights(
    state: State<'_, AppState>,
    id: PlayerId,
) -> Result<bax_engine::PlayerFightArchive, String> {
    state
        .engine
        .player_fights(id)
        .await
        .map_err(rejected("player_fights"))
}
#[tauri::command]
pub async fn radar_distributions(
    state: State<'_, AppState>,
) -> Result<bax_engine::RadarDistributions, String> {
    state
        .engine
        .radar_distributions()
        .await
        .map_err(rejected("radar_distributions"))
}

#[tauri::command]
pub async fn unit_preferences(
    state: State<'_, AppState>,
    ids: Vec<PlayerId>,
) -> Result<BTreeMap<PlayerId, bax_engine::UnitPreference>, String> {
    state
        .engine
        .unit_preferences(ids)
        .await
        .map_err(rejected("unit_preferences"))
}

#[tauri::command]
pub async fn lookup_strength(
    state: State<'_, AppState>,
    id: PlayerId,
) -> Result<Option<bax_engine::StrengthRating>, String> {
    state
        .engine
        .lookup_strength(id)
        .await
        .map_err(rejected("lookup_strength"))
}

#[tauri::command]
pub async fn maggot_scores(
    state: State<'_, AppState>,
    ids: Vec<PlayerId>,
) -> Result<BTreeMap<PlayerId, f64>, String> {
    state
        .engine
        .maggot_scores(ids)
        .await
        .map_err(rejected("maggot_scores"))
}

#[tauri::command]
pub async fn strength_ratings(
    state: State<'_, AppState>,
    ids: Vec<PlayerId>,
) -> Result<BTreeMap<PlayerId, bax_engine::StrengthRating>, String> {
    state
        .engine
        .strength_ratings(ids)
        .await
        .map_err(rejected("strength_ratings"))
}

#[tauri::command]
pub fn stop_player_fights(state: State<'_, AppState>, id: PlayerId) {
    state.engine.stop_player_fights(id);
}
#[tauri::command]
pub async fn sync_player_fights(
    state: State<'_, AppState>,
    id: PlayerId,
    limit: u32,
) -> Result<String, String> {
    state
        .engine
        .sync_player_fights(id, limit)
        .await
        .map_err(rejected("sync_player_fights"))
}
#[tauri::command]
pub async fn refresh_players(state: State<'_, AppState>) -> CommandResult {
    tracing::info!(via = %"界面", "刷新玩家资料");
    state
        .engine
        .refresh_players()
        .await
        .map_err(rejected("refresh_players"))
}

/// 打开所属窗口的系统目录选择器；取消时保留当前日志来源。
#[tauri::command]
pub async fn pick_log_dir(window: Window) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            rfd::FileDialog::new()
                .set_parent(&window)
                .set_title("选择 Broken Arrow 的 GameLogs 目录")
                .pick_folder()
        })
        .await
        .map_err(|e| format!("无法打开目录选择器：{e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Err("请在设置中输入 GameLogs 目录路径".into())
    }
}

/// `dir` 为空表示改回自动定位。
#[tauri::command]
pub async fn set_log_dir(state: State<'_, AppState>, dir: Option<String>) -> CommandResult {
    let dir = dir
        .map(|d| d.trim().to_owned())
        .filter(|d| !d.is_empty())
        .map(PathBuf::from);
    state
        .engine
        .set_log_dir(dir)
        .await
        .map_err(rejected("set_log_dir"))
}

#[tauri::command]
pub async fn pick_log_files(
    window: Window,
    state: State<'_, AppState>,
    multiple: bool,
) -> Result<Vec<PathBuf>, String> {
    #[cfg(windows)]
    {
        let dir = state.engine.snapshot().log.dir.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut dialog = rfd::FileDialog::new()
                .set_parent(&window)
                .add_filter("游戏日志 (*.log)", &["log"]);
            if let Some(dir) = dir {
                dialog = dialog.set_directory(dir);
            }
            if multiple {
                dialog
                    .set_title("选择要导入的游戏日志")
                    .pick_files()
                    .unwrap_or_default()
            } else {
                dialog
                    .set_title("选择要监听的游戏日志")
                    .pick_file()
                    .into_iter()
                    .collect()
            }
        })
        .await
        .map_err(|e| format!("无法打开文件选择器：{e}"))
    }
    #[cfg(not(windows))]
    {
        let _ = (window, state, multiple);
        Err("日志文件选择器仅支持 Windows".into())
    }
}

#[tauri::command]
pub async fn set_log_file(state: State<'_, AppState>, file: PathBuf) -> CommandResult {
    state
        .engine
        .set_log_file(file)
        .await
        .map_err(rejected("set_log_file"))
}

#[tauri::command]
pub async fn reserve_reminder_id(state: State<'_, AppState>) -> Result<u32, String> {
    state
        .engine
        .reserve_reminder_id()
        .await
        .map_err(rejected("reserve_reminder_id"))
}

#[tauri::command]
pub async fn set_reminders(state: State<'_, AppState>, rules: Vec<ReminderRule>) -> CommandResult {
    state
        .engine
        .set_reminders(rules)
        .await
        .map_err(rejected("set_reminders"))
}

/// `elapsed_ms`：此刻处于正式开局后多少毫秒，准备阶段里为负数。
#[tauri::command]
pub async fn calibrate(state: State<'_, AppState>, elapsed_ms: i64) -> CommandResult {
    state
        .engine
        .calibrate(elapsed_ms)
        .await
        .map_err(rejected("calibrate"))
}

#[tauri::command]
pub async fn set_ui_setting(
    state: State<'_, AppState>,
    key: String,
    value: serde_json::Value,
) -> CommandResult {
    // 悬浮窗的位置与锁定状态由外壳维护，不接受前端直接写
    if key == overlay::WINDOW_KEY {
        return Err("这项设置由程序自己维护".to_owned());
    }
    state
        .engine
        .set_ui_setting(key, value)
        .await
        .map_err(rejected("set_ui_setting"))
}

#[tauri::command]
pub fn set_ar_scene(
    app: AppHandle,
    window: tauri::Webview,
    slug: Option<String>,
    phase: u8,
    pins: Vec<crate::ar::runtime::ScenePin>,
) -> CommandResult {
    crate::ar::runtime::set_scene(&app, window.label(), slug, phase, pins)
}

#[tauri::command]
pub fn get_game_autostart() -> Result<bool, String> {
    #[cfg(windows)]
    {
        game_registration()?
            .enabled()
            .map_err(|err| err.to_string())
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}

#[cfg(windows)]
fn game_registration() -> Result<crate::game_watch::Registration, String> {
    let dir = bax_engine::default_data_dir().ok_or("找不到 BAAA 数据目录")?;
    crate::game_watch::Registration::new(&dir).map_err(|err| err.to_string())
}

#[tauri::command]
pub fn set_game_autostart(window: Window, enabled: bool) -> CommandResult {
    if window.label() != crate::app::MAIN_LABEL {
        return Err("请在主窗口设置页操作".into());
    }
    #[cfg(windows)]
    {
        game_registration()?
            .set_enabled(enabled)
            .map_err(|err| format!("无法更新游戏启动监听：{err}"))
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("随游戏启动需要 Windows".into())
    }
}

#[tauri::command]
pub fn set_overlay_locked(app: AppHandle, locked: bool) -> CommandResult {
    overlay::set_locked(&app, locked, "界面").map_err(|e| e.to_string())
}

/// 悬浮窗按内容报告自己的大小（逻辑像素）。开启吸附边缘时保持贴着的边，并留在屏幕里。
#[tauri::command]
pub fn fit_overlay(
    app: AppHandle,
    width: f64,
    height: f64,
    tooltip_top: Option<f64>,
) -> CommandResult {
    overlay::fit(&app, width, height, tooltip_top).map_err(|e| e.to_string())
}

/// 悬浮窗报告锁按钮的位置（物理像素，相对窗口左上角），锁定后鼠标在这里时仍可点击。
#[tauri::command]
pub fn set_overlay_hotspot(
    app: AppHandle,
    hotspot: Option<overlay::Hotspot>,
    extra: Option<Vec<overlay::Hotspot>>,
) {
    overlay::set_hotspot(&app, hotspot, extra.unwrap_or_default());
}

/// 空军计时的当前状态：己方卡组里的战机卡和它们的计时。
#[tauri::command]
pub fn get_air_status(state: State<'_, crate::air::AirState>) -> crate::air::AirStatus {
    state.status()
}

#[tauri::command]
pub fn dismiss_enemy_air_timer(app: AppHandle, key: String) {
    crate::air::dismiss_enemy_timer(&app, &key);
}

#[tauri::command]
pub fn get_overlay_cover(app: AppHandle) -> overlay::HudCover {
    overlay::get_cover(&app)
}

#[tauri::command]
pub fn set_overlay_visible(app: AppHandle, visible: bool) {
    if !visible {
        let _ = overlay::set_input_focus(&app, false);
    }
    overlay::set_visible(&app, visible, "界面");
}

#[tauri::command]
pub fn set_overlay_input_focus(app: AppHandle, enabled: bool) -> CommandResult {
    overlay::set_input_focus(&app, enabled).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn player_detail(
    state: State<'_, AppState>,
    id: u64,
) -> Result<Option<PlayerDetail>, String> {
    state
        .engine
        .player_detail(PlayerId(id))
        .await
        .map_err(rejected("player_detail"))
}

/// `query` 为空时列出最近见过的玩家。
#[tauri::command]
pub async fn search_players(
    state: State<'_, AppState>,
    query: String,
    limit: Option<u32>,
    offset: Option<u32>,
    sort: Option<String>,
    filter: Option<String>,
) -> Result<Vec<PlayerHit>, String> {
    state
        .engine
        .search_players_filtered(
            query,
            limit.unwrap_or(50),
            offset.unwrap_or(0),
            sort.unwrap_or_else(|| "recent".into()),
            filter.unwrap_or_else(|| "all".into()),
        )
        .await
        .map_err(rejected("search_players"))
}

#[tauri::command]
pub async fn cached_badge_profiles(
    state: State<'_, AppState>,
    ids: Vec<PlayerId>,
) -> Result<std::collections::BTreeMap<PlayerId, bax_engine::BadgeProfile>, String> {
    state
        .engine
        .cached_badge_profiles(ids)
        .await
        .map_err(rejected("cached_badge_profiles"))
}

#[tauri::command]
pub async fn search_batrace_players(
    state: State<'_, AppState>,
    query: String,
) -> Result<bax_engine::PlayerSearchResponse, String> {
    state
        .engine
        .search_batrace_players(&query)
        .await
        .map_err(rejected("search_batrace_players"))
}

#[tauri::command]
pub async fn save_batrace_player(
    state: State<'_, AppState>,
    hit: bax_engine::PlayerSearchHit,
) -> CommandResult {
    state
        .engine
        .save_batrace_player(hit)
        .await
        .map_err(rejected("save_batrace_player"))
}

#[tauri::command]
pub async fn set_player_favorite(
    state: State<'_, AppState>,
    id: u64,
    favorite: bool,
) -> CommandResult {
    state
        .engine
        .set_player_favorite(PlayerId(id), favorite)
        .await
        .map_err(rejected("set_player_favorite"))
}

/// `body` 为空时删除备注。
#[tauri::command]
pub async fn set_note(state: State<'_, AppState>, id: u64, body: String) -> CommandResult {
    state
        .engine
        .set_note(PlayerId(id), body)
        .await
        .map_err(rejected("set_note"))
}

#[tauri::command]
pub async fn refresh_player(state: State<'_, AppState>, id: u64) -> CommandResult {
    state
        .engine
        .refresh_player(PlayerId(id))
        .await
        .map_err(rejected("refresh_player"))
}

/// 比赛记录，新的在前。
#[tauri::command]
pub async fn match_history(
    state: State<'_, AppState>,
    limit: Option<u32>,
    offset: Option<u32>,
    query: Option<String>,
    player: Option<PlayerId>,
) -> Result<Vec<HistoryRow>, String> {
    state
        .engine
        .search_match_history(
            limit.unwrap_or(100),
            offset.unwrap_or(0),
            query.unwrap_or_default(),
            player,
        )
        .await
        .map_err(rejected("match_history"))
}

/// 一场比赛的战后分析；还没有战报时为 null。
#[tauri::command]
pub async fn match_report(
    state: State<'_, AppState>,
    id: u64,
) -> Result<Option<MatchReportView>, String> {
    state
        .engine
        .match_report(MatchId(id))
        .await
        .map_err(rejected("match_report"))
}

#[tauri::command]
pub async fn match_destructions(
    state: State<'_, AppState>,
    id: MatchId,
) -> Result<Option<bax_engine::replay::MatchDestructions>, String> {
    state.engine.match_destructions(id).await
}

#[tauri::command]
pub async fn match_replay(
    state: State<'_, AppState>,
    id: MatchId,
) -> Result<Option<bax_engine::replay::MatchReplay>, String> {
    state.engine.match_replay(id).await
}

/// 本场回放整理成的场景（一场 30 分钟的对局约 10 MB JSON）。
#[tauri::command]
pub async fn replay_scene(
    state: State<'_, AppState>,
    id: MatchId,
) -> Result<Option<bax_engine::replay_scene::ReplaySceneFile>, String> {
    state.engine.replay_scene(id).await
}

#[tauri::command]
pub async fn has_match_replay(state: State<'_, AppState>, id: MatchId) -> Result<bool, String> {
    Ok(state.engine.has_match_replay(id).await)
}

#[tauri::command]
pub async fn import_replay(
    window: Window,
    state: State<'_, AppState>,
    id: MatchId,
) -> Result<Option<bax_engine::replay::MatchReplay>, String> {
    #[cfg(windows)]
    {
        let path = tauri::async_runtime::spawn_blocking(move || {
            let mut dialog = rfd::FileDialog::new()
                .set_parent(&window)
                .set_title("选择本场比赛的回放")
                .add_filter("Broken Arrow 回放 (*.replay.zip)", &["zip"]);
            if let Some(dir) = bax_engine::replay::game_dir().filter(|dir| dir.is_dir()) {
                dialog = dialog.set_directory(dir);
            }
            dialog.pick_file()
        })
        .await
        .map_err(|err| format!("打开回放选择器失败：{err}"))?;
        match path {
            Some(path) => state.engine.import_replay(id, path).await.map(Some),
            None => Ok(None),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, state, id);
        Err("回放选择器仅支持 Windows".into())
    }
}

#[tauri::command]
pub async fn download_replay(
    state: State<'_, AppState>,
    id: MatchId,
) -> Result<bax_engine::replay::MatchReplay, String> {
    state.engine.download_replay(id).await
}

#[tauri::command]
pub async fn locate_match_file(
    state: State<'_, AppState>,
    id: MatchId,
) -> Result<bax_engine::MatchFile, String> {
    state
        .engine
        .match_file(id)
        .await
        .map_err(rejected("locate_match_file"))
}

#[tauri::command]
pub async fn open_match_report_file(
    state: State<'_, AppState>,
    id: MatchId,
) -> Result<PathBuf, String> {
    let path = state
        .engine
        .report_file(id)
        .await
        .map_err(rejected("open_match_report_file"))?;
    std::process::Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("战报已保存，打开文件失败：{e}"))?;
    Ok(path)
}

#[tauri::command]
pub async fn reveal_file_location(path: PathBuf) -> CommandResult {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    if !path.is_file() {
        return Err("文件已移动或删除，请重新定位。".into());
    }
    reveal_in_explorer(&path, true).map_err(|e| format!("无法打开资源管理器：{e}"))
}

/// 立即去取一场比赛的战报。
#[tauri::command]
pub async fn fetch_report(state: State<'_, AppState>, id: u64) -> CommandResult {
    state
        .engine
        .fetch_report(MatchId(id))
        .await
        .map_err(rejected("fetch_report"))
}

/// 导入指定日志文件；未指定文件时导入当前游戏日志目录。
#[tauri::command]
pub async fn import_history(
    state: State<'_, AppState>,
    files: Option<Vec<PathBuf>>,
) -> Result<ImportSummary, String> {
    match files {
        Some(files) => state.engine.import_log_files(files).await,
        None => state.engine.import_history().await,
    }
    .map_err(rejected("import_history"))
}

/// 窗口要在异步命令里创建：同步命令跑在主线程上，在那里建窗口会卡住事件循环。
#[tauri::command]
pub async fn open_main_window(app: AppHandle) -> CommandResult {
    show_main_window(&app);
    Ok(())
}

// ---------------------------------------------------------------- 诊断（ADR-0007）

/// 每个窗口每分钟最多记录的前端错误条数。
const UI_ERRORS_PER_MINUTE: u32 = 20;
const MESSAGE_LIMIT: usize = 2_000;
const STACK_LIMIT: usize = 4_000;

/// 前端错误的限流：按窗口计数，每分钟清零。
#[derive(Debug, Default)]
pub struct UiErrorLimiter {
    windows: Mutex<HashMap<String, Budget>>,
}

#[derive(Debug)]
struct Budget {
    since: Instant,
    count: u32,
    suppressed: u32,
}

impl UiErrorLimiter {
    /// 这一条是否记录；返回值的第二项是上一分钟里因限流没有记录的条数。
    fn admit(&self, window: &str) -> (bool, u32) {
        let Ok(mut windows) = self.windows.lock() else {
            return (false, 0);
        };
        let entry = windows.entry(window.to_owned()).or_insert(Budget {
            since: Instant::now(),
            count: 0,
            suppressed: 0,
        });
        let mut carried = 0;
        if entry.since.elapsed() >= Duration::from_secs(60) {
            carried = std::mem::take(&mut entry.suppressed);
            entry.since = Instant::now();
            entry.count = 0;
        }
        if entry.count < UI_ERRORS_PER_MINUTE {
            entry.count += 1;
            (true, carried)
        } else {
            entry.suppressed += 1;
            (false, carried)
        }
    }
}

fn truncate(text: &str, limit: usize) -> &str {
    match text.char_indices().nth(limit) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// 前端未捕获的异常、未处理的 Promise 拒绝和 Vue 渲染错误。前端不写文件，交给这里记录。
#[tauri::command]
pub fn report_ui_error(
    window: Window,
    limiter: State<'_, UiErrorLimiter>,
    kind: String,
    message: String,
    stack: Option<String>,
) {
    let label = window.label().to_owned();
    let (admitted, suppressed) = limiter.admit(&label);
    if suppressed > 0 {
        tracing::warn!(target: "bax_ui", window = %label, suppressed, "前端错误过多，上一分钟有部分没有记录");
    }
    if !admitted {
        return;
    }
    let kind = truncate(&kind, 32);
    let message = truncate(&message, MESSAGE_LIMIT);
    match stack.as_deref().map(|s| truncate(s, STACK_LIMIT)) {
        Some(stack) => {
            tracing::warn!(target: "bax_ui", window = %label, kind = %kind, stack = %stack, "前端错误：{message}")
        }
        None => {
            tracing::warn!(target: "bax_ui", window = %label, kind = %kind, "前端错误：{message}")
        }
    }
}

#[tauri::command]
pub fn open_diag_dir(state: State<'_, AppState>) -> CommandResult {
    let dir = state.diag.dir().ok_or("没有写诊断日志")?;
    reveal_in_explorer(dir, false).map_err(|e| format!("无法打开资源管理器：{e}"))
}

/// 导出最近两次运行的诊断包，在资源管理器里选中它，返回文件路径。
#[tauri::command]
pub async fn export_diag(state: State<'_, AppState>) -> Result<String, String> {
    let Some(dir) = state.diag.dir().map(PathBuf::from) else {
        return Err("没有写诊断日志".to_owned());
    };
    tracing::info!("导出诊断包");
    state.diag.flush();
    let exported =
        tauri::async_runtime::spawn_blocking(move || diag::export(&dir, &ExportOptions::default()))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("导出失败：{e}"))?;
    if let Err(err) = reveal_in_explorer(&exported.path, true) {
        tracing::warn!(error = %err, "无法在资源管理器里显示诊断包");
    }
    Ok(exported.path.display().to_string())
}

// ---------------------------------------------------------------- 局内战术辅助（100% EAC 安全只读接口）

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnDeckCardView {
    pub category: crate::air::deck::DeckCategory,
    pub unit_id: u32,
    pub name: String,
    pub count: u32,
    pub cost: i64,
    pub optics_ground: f64,
    pub optics_low_alt: f64,
    pub optics_high_alt: f64,
    pub stealth: f64,
    pub radar_low_alt: f64,
    pub radar_high_alt: f64,
    pub is_air_defense_radar: bool,
    pub air_loadout: Option<crate::air::model::Loadout>,
    pub ground_cooldown: Option<DeckCooldownEstimate>,
    pub transport_id: Option<u32>,
    pub transport_name: Option<String>,
    pub transport_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OwnDeckSource {
    MatchLog,
    Manual,
    PreviewFallback,
    None,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnDeckBrief {
    pub deck_name: Option<String>,
    pub deck_source: OwnDeckSource,
    pub decks_dir_path: Option<String>,
    pub available_decks: Vec<String>,
    pub spec1: Option<u32>,
    pub spec2: Option<u32>,
    pub live_game_version: Option<String>,
    pub air_catalog_version: String,
    pub ground_cooldown_catalog_version: String,
    pub cards: Vec<OwnDeckCardView>,
    pub radar_card_count: u32,
    pub total_cards: u32,
}

fn load_full_deck(
    snapshot: &Snapshot,
    requested: Option<String>,
) -> (
    Option<String>,
    OwnDeckSource,
    Option<String>,
    Vec<String>,
    Option<crate::air::deck::FullDeck>,
) {
    let Some(dir) = crate::air::deck::decks_dir() else {
        return (None, OwnDeckSource::None, None, Vec::new(), None);
    };
    let dir_str = Some(dir.display().to_string());
    let available = crate::air::deck::list_decks(&dir);

    let manual = requested
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if let Some(name) = manual
        && let Some(deck) = crate::air::deck::read_full_deck(&dir, &name)
    {
        return (
            Some(name),
            OwnDeckSource::Manual,
            dir_str,
            available,
            Some(deck),
        );
    }

    let from_log = snapshot
        .current
        .as_ref()
        .and_then(|m| m.deck.clone())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    if let Some(name) = from_log
        && let Some(deck) = crate::air::deck::read_full_deck(&dir, &name)
    {
        return (
            Some(name),
            OwnDeckSource::MatchLog,
            dir_str,
            available,
            Some(deck),
        );
    }

    if let Some(first) = available.first().cloned()
        && let Some(deck) = crate::air::deck::read_full_deck(&dir, &first)
    {
        return (
            Some(first),
            OwnDeckSource::PreviewFallback,
            dir_str,
            available,
            Some(deck),
        );
    }

    (None, OwnDeckSource::None, dir_str, available, None)
}

fn has_sead_munitions(loadout: &crate::air::model::Loadout) -> bool {
    loadout.options.iter().any(|opt| {
        let lower = opt.to_ascii_lowercase();
        lower.contains("harm")
            || lower.contains("aargm")
            || lower.contains("kh-31")
            || lower.contains("kh31")
            || lower.contains("kh-58")
            || lower.contains("kh58")
            || lower.contains("sead")
            || lower.contains("anti-rad")
    })
}

#[tauri::command]
pub fn search_unit_specs(
    query: String,
    filter: Option<String>,
    limit: Option<usize>,
) -> Vec<UnitSpec> {
    unit_catalog::search_units_filtered(&query, filter.as_deref(), limit.unwrap_or(24).clamp(1, 60))
        .into_iter()
        .cloned()
        .collect()
}

#[tauri::command]
pub fn list_specializations() -> Vec<SpecOption> {
    threat_brief::available_specs()
}

#[tauri::command]
pub fn get_unit_spec(id: u32) -> Option<UnitSpec> {
    unit_catalog::unit_spec(id).cloned()
}

#[tauri::command]
pub fn compute_mutual_spotting(query: SpottingQuery) -> Option<SpottingResult> {
    unit_catalog::compute_mutual_spotting(&query)
}

#[tauri::command]
pub fn get_own_deck_brief(state: State<'_, AppState>, deck_name: Option<String>) -> OwnDeckBrief {
    let snapshot = state.engine.snapshot();
    let live_game_version = snapshot.game_version.clone();
    let (chosen, deck_source, decks_dir_path, available_decks, full_deck) =
        load_full_deck(&snapshot, deck_name);
    let air_catalog_version = crate::air::model::game_version().to_owned();
    let ground_cooldown_catalog_version = bax_core::loadout::VERSION.to_owned();

    let Some(deck) = full_deck else {
        return OwnDeckBrief {
            deck_name: chosen,
            deck_source,
            decks_dir_path,
            available_decks,
            spec1: None,
            spec2: None,
            live_game_version,
            air_catalog_version,
            ground_cooldown_catalog_version,
            cards: Vec::new(),
            radar_card_count: 0,
            total_cards: 0,
        };
    };

    let cat = unit_catalog::catalog();
    let mut cards = Vec::with_capacity(deck.cards.len());
    let mut radar_card_count = 0u32;

    for card in deck.cards {
        let Ok(uid) = u32::try_from(card.unit_id) else {
            continue;
        };
        let spec = cat.get(uid);
        let is_aircraft = card.category == crate::air::deck::DeckCategory::Aircrafts;
        let air_loadout = is_aircraft
            .then(|| crate::air::model::loadout(card.unit_id, &card.option_ids))
            .flatten();
        let ground_cooldown = (!is_aircraft).then(|| {
            cooldowns::ground_or_heli_death_cooldown(
                card.unit_id,
                &card.option_ids,
                live_game_version.as_deref(),
            )
        });
        // 1.3.0 优先采用 1.3.0 战机目录或 1.3.0 单位目录造价；仅在严格匹配 1.2.2.1 版本时才采纳旧目录造价
        let exact_1221_cost = ground_cooldown
            .as_ref()
            .filter(|g| g.source == DeckCooldownSource::Exact1221)
            .and_then(|g| g.catalog_points);
        let cost = air_loadout
            .as_ref()
            .map(|l| l.cost)
            .or(exact_1221_cost)
            .unwrap_or_else(|| spec.map_or(0, |s| s.cost.round() as i64));
        let is_radar = spec.is_some_and(|s| s.is_air_defense_radar);
        if is_radar {
            radar_card_count += 1;
        }
        let transport_id = card.transport_id.and_then(|id| u32::try_from(id).ok());
        let transport_name = transport_id.map(|tid| {
            cat.get(tid)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| format!("#{tid}"))
        });
        cards.push(OwnDeckCardView {
            category: card.category,
            unit_id: uid,
            name: air_loadout
                .as_ref()
                .map(|l| l.name.clone())
                .or_else(|| spec.map(|s| s.name.clone()))
                .unwrap_or_else(|| format!("#{uid}")),
            count: card.count,
            cost,
            optics_ground: spec.map_or(0.0, |s| s.optics_ground),
            optics_low_alt: spec.map_or(0.0, |s| s.optics_low_alt),
            optics_high_alt: spec.map_or(0.0, |s| s.optics_high_alt),
            stealth: spec.map_or(1.0, |s| s.stealth),
            radar_low_alt: spec.map_or(0.0, |s| s.radar_low_alt),
            radar_high_alt: spec.map_or(0.0, |s| s.radar_high_alt),
            is_air_defense_radar: is_radar,
            air_loadout,
            ground_cooldown,
            transport_id,
            transport_name,
            transport_count: card.transport_count,
        });
    }

    let total_cards = cards.len() as u32;
    OwnDeckBrief {
        deck_name: chosen.or_else(|| (!deck.name.is_empty()).then_some(deck.name)),
        deck_source,
        decks_dir_path,
        available_decks,
        spec1: deck.spec1,
        spec2: deck.spec2,
        live_game_version,
        air_catalog_version,
        ground_cooldown_catalog_version,
        cards,
        radar_card_count,
        total_cards,
    }
}

#[tauri::command]
pub fn get_threat_brief(
    state: State<'_, AppState>,
    enemy_spec_ids: Vec<u32>,
    deck_name: Option<String>,
) -> ThreatBrief {
    let snapshot = state.engine.snapshot();
    let (_, _, _, _, full_deck) = load_full_deck(&snapshot, deck_name);
    let mut own_cards: Vec<(u32, u32)> = Vec::new();
    let mut explicit_sead_cards = 0u32;
    if let Some(deck) = full_deck {
        for card in deck.cards {
            if let Ok(uid) = u32::try_from(card.unit_id) {
                own_cards.push((uid, card.count));
                if card.category == crate::air::deck::DeckCategory::Aircrafts
                    && crate::air::model::loadout(card.unit_id, &card.option_ids)
                        .as_ref()
                        .is_some_and(has_sead_munitions)
                {
                    explicit_sead_cards = explicit_sead_cards.saturating_add(card.count);
                }
            }
            if let Some(tid) = card.transport_id.and_then(|id| u32::try_from(id).ok()) {
                own_cards.push((tid, card.transport_count.max(1)));
            }
        }
    }
    threat_brief::build_threat_brief_detailed(&enemy_spec_ids, &own_cards, explicit_sead_cards)
}

#[tauri::command]
pub fn get_ranked_reminder_presets() -> Vec<ReminderPreset> {
    bax_core::reminder::ranked_phase_presets()
}

fn collect_whitelist_cards(
    full_deck: Option<&crate::air::deck::FullDeck>,
    live_game_version: Option<&str>,
) -> Vec<DeckWhitelistCard> {
    let Some(deck) = full_deck else {
        return Vec::new();
    };
    let cat = unit_catalog::catalog();
    let mut out = Vec::with_capacity(deck.cards.len());
    for card in &deck.cards {
        let Ok(uid) = u32::try_from(card.unit_id) else {
            continue;
        };
        let spec = cat.get(uid);
        let is_aircraft = card.category == crate::air::deck::DeckCategory::Aircrafts;
        let air_loadout = is_aircraft
            .then(|| crate::air::model::loadout(card.unit_id, &card.option_ids))
            .flatten();
        let ground_cooldown = (!is_aircraft).then(|| {
            cooldowns::ground_or_heli_death_cooldown(
                card.unit_id,
                &card.option_ids,
                live_game_version,
            )
        });
        let exact_1221_cost = ground_cooldown
            .as_ref()
            .filter(|g| g.source == DeckCooldownSource::Exact1221)
            .and_then(|g| g.catalog_points);
        let cost = air_loadout
            .as_ref()
            .map(|l| l.cost)
            .or(exact_1221_cost)
            .unwrap_or_else(|| spec.map_or(0, |s| s.cost.round() as i64));
        let name = air_loadout
            .as_ref()
            .map(|l| l.name.clone())
            .or_else(|| spec.map(|s| s.name.clone()))
            .unwrap_or_else(|| format!("#{uid}"));
        let is_sead = air_loadout.as_ref().is_some_and(has_sead_munitions);
        let is_logistic = card.category == crate::air::deck::DeckCategory::Logistic;
        out.push(DeckWhitelistCard {
            unit_id: uid,
            name,
            count: card.count,
            cost,
            is_logistic,
            is_sead,
        });
        if let Some(tid) = card.transport_id.and_then(|id| u32::try_from(id).ok()) {
            let tspec = cat.get(tid);
            out.push(DeckWhitelistCard {
                unit_id: tid,
                name: tspec
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| format!("#{tid}")),
                count: card.transport_count.max(1),
                cost: tspec.map_or(0, |s| s.cost.round() as i64),
                is_logistic: false,
                is_sead: false,
            });
        }
    }
    out
}

#[tauri::command]
pub fn get_deck_health(state: State<'_, AppState>, deck_name: Option<String>) -> DeckHealthAudit {
    let snapshot = state.engine.snapshot();
    let (_, _, _, _, full_deck) = load_full_deck(&snapshot, deck_name);
    let cards = collect_whitelist_cards(full_deck.as_ref(), snapshot.game_version.as_deref());
    threat_brief::audit_deck_health(&cards)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ByokAdvisorConfig {
    pub enabled: bool,
    /// `"openai"` | `"gemini"` | `"ollama"`
    pub provider: String,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub api_key: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenerAnchorContext {
    pub objective: String,
    pub kind: String,
    pub rationale: String,
}

fn build_byok_prompt(
    map_name: Option<&str>,
    objectives: &[String],
    anchors: &[OpenerAnchorContext],
    enemy_spec_ids: &[u32],
    whitelist: &[DeckWhitelistCard],
    budget: i64,
) -> String {
    let enemy_summary = if enemy_spec_ids.is_empty() {
        "未知（按常规排位 5v5 均衡开局防武直与装甲抢点）".to_owned()
    } else {
        let brief = threat_brief::build_threat_brief(enemy_spec_ids, &[]);
        brief
            .enemy_specs
            .iter()
            .map(|s| format!("{}({})", s.spec_name, s.tags.join("/")))
            .collect::<Vec<_>>()
            .join("、")
    };
    let anchor_lines: String = anchors
        .iter()
        .take(12)
        .map(|a| format!("- {} [{}]: {}", a.objective, a.kind, a.rationale))
        .collect::<Vec<_>>()
        .join("\n");
    let whitelist_json: Vec<serde_json::Value> = whitelist
        .iter()
        .filter(|c| c.count > 0 && c.cost > 0)
        .map(|c| {
            serde_json::json!({
                "unitId": c.unit_id,
                "name": c.name,
                "cost": c.cost,
                "maxCount": c.count
            })
        })
        .collect();
    let whitelist_text = serde_json::to_string(&whitelist_json).unwrap_or_else(|_| "[]".to_owned());

    format!(
        "你是 Broken Arrow 5v5 战术参谋。请严格仅从以下己方 .dek 白名单中规划首波出兵单，总造价不得超过 {budget} 分，不得编造任何白名单之外的 unitId，每个单位 count 不得超过 maxCount。\n\
地图：{}\n\
排位点位：{}\n\
敌方可能专精威胁：{enemy_summary}\n\
地形关键锚点：\n{}\n\
己方 .dek 可用单位白名单 JSON：{whitelist_text}\n\
请只输出纯 JSON（不要输出多余解释），格式严格为：\n\
{{\"summary\":\"一句话开局思路\",\"allocations\":[{{\"unitId\":123,\"count\":1,\"objective\":\"点位名\",\"role\":\"①侦察眼位/②反斜面防空/③咽喉伏击/补给\",\"reason\":\"简短战术理由\"}}]}}",
        map_name.unwrap_or("未指定地图"),
        if objectives.is_empty() {
            "Alpha / Bravo".to_owned()
        } else {
            objectives.join("、")
        },
        if anchor_lines.is_empty() {
            "（无锚点摘要）".to_owned()
        } else {
            anchor_lines
        }
    )
}

async fn request_byok_opener(cfg: &ByokAdvisorConfig, prompt: &str) -> Result<String, String> {
    let base = cfg.base_url.trim().trim_end_matches('/');
    if !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err("BYOK Base URL 须以 http:// 或 https:// 开头".to_owned());
    }
    let model = cfg.model.trim();
    if model.is_empty() {
        return Err("BYOK 模型名称为空".to_owned());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败：{e}"))?;

    let provider = cfg.provider.trim().to_ascii_lowercase();
    if provider == "gemini" {
        if cfg.api_key.trim().is_empty() {
            return Err("Gemini 模式未配置 API Key".to_owned());
        }
        let endpoint = if base.contains(":generateContent") {
            base.to_owned()
        } else if base.ends_with("/models") {
            format!("{base}/{model}:generateContent")
        } else {
            format!("{base}/v1beta/models/{model}:generateContent")
        };
        let body = serde_json::json!({
            "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
            "generationConfig": {
                "temperature": 0.2,
                "responseMimeType": "application/json"
            }
        });
        let resp = client
            .post(&endpoint)
            .header("x-goog-api-key", cfg.api_key.trim())
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Gemini 请求失败：{e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Gemini 返回 HTTP {}", resp.status().as_u16()));
        }
        let val: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("Gemini 响应读取失败：{e}"))?;
        val["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| "Gemini 响应缺少文本内容".to_owned())
    } else if provider == "ollama" {
        let endpoint = if base.ends_with("/api/chat") {
            base.to_owned()
        } else {
            format!("{base}/api/chat")
        };
        let body = serde_json::json!({
            "model": model,
            "stream": false,
            "format": "json",
            "messages": [
                { "role": "system", "content": "你只输出严格合法的 JSON，不编造任何不在白名单中的 unitId。" },
                { "role": "user", "content": prompt }
            ]
        });
        let resp = client
            .post(&endpoint)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Ollama 请求失败：{e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Ollama 返回 HTTP {}", resp.status().as_u16()));
        }
        let val: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("Ollama 响应读取失败：{e}"))?;
        val["message"]["content"]
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| "Ollama 响应缺少 message.content".to_owned())
    } else {
        if cfg.api_key.trim().is_empty() {
            return Err("OpenAI 兼容接口未配置 API Key".to_owned());
        }
        let endpoint = if base.ends_with("/chat/completions") {
            base.to_owned()
        } else {
            format!("{base}/chat/completions")
        };
        let body = serde_json::json!({
            "model": model,
            "temperature": 0.2,
            "response_format": { "type": "json_object" },
            "messages": [
                { "role": "system", "content": "你只输出严格合法的 JSON，不编造任何不在白名单中的 unitId。" },
                { "role": "user", "content": prompt }
            ]
        });
        let resp = client
            .post(&endpoint)
            .bearer_auth(cfg.api_key.trim())
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("BYOK 请求失败：{e}"))?;
        if !resp.status().is_success() {
            return Err(format!("BYOK 返回 HTTP {}", resp.status().as_u16()));
        }
        let val: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("BYOK 响应读取失败：{e}"))?;
        val["choices"][0]["message"]["content"]
            .as_str()
            .map(ToOwned::to_owned)
            .ok_or_else(|| "BYOK 响应缺少 choices[0].message.content".to_owned())
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn generate_opener_plan(
    state: State<'_, AppState>,
    deck_name: Option<String>,
    map_name: Option<String>,
    objectives: Vec<String>,
    anchors: Vec<OpenerAnchorContext>,
    enemy_spec_ids: Vec<u32>,
    budget: Option<i64>,
    byok: Option<ByokAdvisorConfig>,
) -> Result<OpenerPlan, String> {
    let snapshot = state.engine.snapshot();
    let (_, _, _, _, full_deck) = load_full_deck(&snapshot, deck_name);
    let cards = collect_whitelist_cards(full_deck.as_ref(), snapshot.game_version.as_deref());
    let budget = budget.unwrap_or(1000).clamp(200, 3000);

    let Some(cfg) = byok.filter(|c| c.enabled) else {
        return Ok(threat_brief::build_rule_based_opener_plan(
            &cards,
            &objectives,
            budget,
        ));
    };
    if cards.is_empty() {
        return Ok(threat_brief::build_rule_based_opener_plan(
            &cards,
            &objectives,
            budget,
        ));
    }

    let prompt = build_byok_prompt(
        map_name.as_deref(),
        &objectives,
        &anchors,
        &enemy_spec_ids,
        &cards,
        budget,
    );
    let plan = match request_byok_opener(&cfg, &prompt).await {
        Ok(raw_text) => match threat_brief::parse_byok_opener_json(&raw_text) {
            Ok((summary, raw_items)) => threat_brief::validate_byok_opener_plan(
                &raw_items,
                &cards,
                &objectives,
                budget,
                summary,
            ),
            Err(err) => {
                tracing::warn!(provider = %cfg.provider, error = %err, "BYOK 出兵 JSON 解析失败，回退本地规则");
                let mut fallback =
                    threat_brief::build_rule_based_opener_plan(&cards, &objectives, budget);
                fallback.source = OpenerPlanSource::ByokFallback;
                fallback
                    .warnings
                    .push(format!("{err}，已自动回退本地规则出兵单"));
                fallback
            }
        },
        Err(err) => {
            tracing::warn!(provider = %cfg.provider, error = %err, "BYOK 请求失败，回退本地规则");
            let mut fallback =
                threat_brief::build_rule_based_opener_plan(&cards, &objectives, budget);
            fallback.source = OpenerPlanSource::ByokFallback;
            fallback
                .warnings
                .push(format!("{err}，已自动回退本地规则出兵单"));
            fallback
        }
    };
    Ok(plan)
}
