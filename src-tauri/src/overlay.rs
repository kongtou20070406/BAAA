//! 对局悬浮窗。
//!
//! 悬浮窗是一个透明、置顶、不出现在任务栏、不能获得焦点的窗口。两种模式：
//! 锁定时鼠标穿透到下面的游戏，只有锁按钮还能点；解锁时可以拖动、点全部按钮。
//! 显示和隐藏都不激活窗口，免得把焦点从游戏抢走（独占全屏时抢焦点会让游戏最小化）。
//! 这些行为是否在各种显示模式下都成立，由验证 1 在实机上确认。
//!
//! 开启吸附边缘（界面设置 `ui.overlay` 的 `snapEdges`，默认开启）时，拖动松手后离屏幕工作区的边不远就贴过去；
//! 页面按内容改变窗口大小时保持贴着的边，并留在工作区里。几何计算见 `snap` 模块。

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, PhysicalPosition, PhysicalSize,
    WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::app::AppState;
use crate::{placement, snap};

#[cfg(any(windows, test))]
mod recovery;

pub const LABEL: &str = "overlay";
/// 悬浮窗锁定状态。旧版保存在此的坐标用于首次恢复。
pub const WINDOW_KEY: &str = "ui.overlay.window";
const ALERTS_KEY: &str = "ui.alerts";
/// 悬浮窗设置，外壳读取的字段见 `Appearance`。
const APPEARANCE_KEY: &str = "ui.overlay";
/// 安全合规分层开关（L0 / L1 / L2），默认值与 `src/shared/settings.ts` 保持一致。
const COMPLIANCE_KEY: &str = "ui.compliance";
/// 拖动松手后离工作区边缘多近就贴过去，逻辑像素。与原型相同。
const SNAP_DISTANCE: f64 = 18.0;
/// 移动停下多久后看是否松手、是否贴边。
const SNAP_DELAY: Duration = Duration::from_millis(150);
/// 锁定期间鼠标进入或离开锁按钮。载荷是 `bool`，悬浮窗据此显示按钮的悬停样式：
/// 窗口恢复穿透后页面收不到鼠标离开的事件，不能靠 CSS 的 `:hover`。
pub const LOCK_HOVER_EVENT: &str = "bax://overlay-lock-hover";
/// 顶部原版 HUD 覆盖模式状态与建议尺寸（逻辑像素）。
pub const COVER_EVENT: &str = "bax://overlay-cover";
/// 标定分辨率（1600p）下覆盖游戏原版顶部计分栏的建议物理宽度。
const NATIVE_HUD_WIDTH_1600: f64 = 932.0;
/// 锁定期间检查鼠标位置的间隔。
const POLL_INTERVAL: Duration = Duration::from_millis(40);
const WIDTH: f64 = 340.0;
const INITIAL_HEIGHT: f64 = 120.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct WindowSettings {
    locked: bool,
    /// 逻辑像素。没有保存过时放在主显示器右上角。
    x: Option<f64>,
    y: Option<f64>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AlertSettings {
    sound: bool,
    show_overlay: bool,
}

impl Default for AlertSettings {
    fn default() -> Self {
        AlertSettings {
            sound: true,
            show_overlay: true,
        }
    }
}

/// `ui.overlay` 里外壳要读的部分。默认值与界面一侧（`src/shared/settings.ts`）保持一致。
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Appearance {
    snap_edges: bool,
    cover_top_hud: bool,
    air_prediction_enabled: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            snap_edges: true,
            cover_top_hud: true,
            air_prediction_enabled: false,
        }
    }
}

/// `ui.compliance` 里外壳要读的分层开关。L1 与 L2 默认全部关闭，须用户显式开启。
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ComplianceSettings {
    l0_offline_tools: bool,
    l1_own_hud_adjutant: bool,
    l1_sound_enabled: bool,
    l1_voice_enabled: bool,
    l2_enemy_marker_scan: bool,
}

impl Default for ComplianceSettings {
    fn default() -> Self {
        ComplianceSettings {
            l0_offline_tools: true,
            l1_own_hud_adjutant: false,
            l1_sound_enabled: true,
            l1_voice_enabled: false,
            l2_enemy_marker_scan: false,
        }
    }
}

/// 通知悬浮窗页面的覆盖模式状态与建议尺寸（逻辑像素，对齐原版顶部计分栏）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HudCover {
    pub active: bool,
    pub width: f64,
    pub height: f64,
}

/// 锁按钮在窗口里的位置，物理像素，相对窗口左上角。由悬浮窗页面报告。
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Hotspot {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Hotspot {
    #[cfg_attr(not(windows), allow(dead_code))]
    fn contains(&self, (x, y): (i32, i32)) -> bool {
        let (x, y) = (f64::from(x), f64::from(y));
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// 锁定期间的鼠标穿透状态。只在主线程上改窗口样式，轮询线程只读鼠标位置。
#[derive(Debug, Default)]
struct Pointer {
    locked: bool,
    /// 局内抽屉输入模式（如 Ctrl+Alt+U 兵种搜索）激活时暂停自动鼠标穿透。
    input_active: bool,
    hotspot: Option<Hotspot>,
    /// 锁定时同样要能点的其它区域（空军计时的按钮与战术抽屉）。
    extra: Vec<Hotspot>,
    /// 当前是否穿透。锁定时为 `true`，鼠标在热点上或输入模式开启时暂时为 `false`。
    passthrough: bool,
    /// 每次锁定加一；旧的轮询线程看到编号变了就退出。
    generation: u64,
}

/// 悬浮窗自己的状态。
#[derive(Debug, Default)]
struct OverlayState {
    settings: Mutex<WindowSettings>,
    tooltip_top: Mutex<Option<f64>>,
    cover_view: Mutex<HudCover>,
    /// 用户主动拖动过悬浮窗后不再自动归位到顶部正中，保持完全自由滑动。
    cover_user_moved: AtomicBool,
    cover_placed_once: AtomicBool,
    /// 输入模式开启前的前台窗口句柄（通常是 Broken Arrow 游戏窗口），关闭输入模式时归还焦点。
    input_focus_prev: Mutex<Option<usize>>,
    /// 每次移动加一，只在最后一次移动停下后贴边。
    moves: Arc<AtomicU64>,
    pointer: Arc<Mutex<Pointer>>,
    /// 用户的显示意图与系统观测状态分开，系统隐藏窗口时仍可恢复。
    visible_requested: AtomicBool,
    #[cfg(windows)]
    recovery: Mutex<recovery::Recovery>,
}

fn read<T: for<'de> Deserialize<'de> + Default>(
    ui: &BTreeMap<String, serde_json::Value>,
    key: &str,
) -> T {
    ui.get(key)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

pub fn create(
    app: &AppHandle,
    ui: &BTreeMap<String, serde_json::Value>,
    show: bool,
) -> tauri::Result<()> {
    let settings: WindowSettings = read(ui, WINDOW_KEY);
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
        .title("BAAA 悬浮窗")
        .inner_size(WIDTH, INITIAL_HEIGHT)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()?;

    placement::attach(&window, || {
        if let (Some(x), Some(y)) = (settings.x, settings.y) {
            let legacy = LogicalPosition::new(x, y);
            for monitor in window.available_monitors()? {
                let at: PhysicalPosition<i32> = legacy.to_physical(monitor.scale_factor());
                let area = monitor.work_area();
                if at.x >= area.position.x
                    && at.y >= area.position.y
                    && at.x < area.position.x + area.size.width as i32
                    && at.y < area.position.y + area.size.height as i32
                {
                    return window.set_position(at);
                }
            }
        }
        if let Some(position) = default_position(&window) {
            window.set_position(position)?;
        }
        Ok(())
    });
    log_placement(&window);

    let state = OverlayState {
        settings: Mutex::new(settings),
        ..OverlayState::default()
    };
    app.manage(state);
    apply_lock(app, &window, settings.locked);
    app.state::<AppState>()
        .update_status(app, |s| s.overlay_locked = settings.locked);

    let handle = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) => {
            #[cfg(windows)]
            if crate::win32::mouse_button_down() {
                handle
                    .state::<OverlayState>()
                    .cover_user_moved
                    .store(true, Ordering::SeqCst);
            }
            schedule_snap(&handle);
        }
        // 用户点击回到游戏或 Alt+Tab 切走时，自动退出输入模式并恢复 WS_EX_NOACTIVATE（不抢回焦点）。
        WindowEvent::Focused(false) => {
            exit_input_focus_on_blur(&handle);
        }
        _ => {}
    });

    if show {
        set_visible(app, true, "启动");
    }
    #[cfg(windows)]
    watch_visibility(app.clone());
    Ok(())
}

/// 悬浮窗所在的显示器与缩放，诊断多显示器和缩放问题时用。
fn log_placement(window: &WebviewWindow) {
    let monitor = window.current_monitor().ok().flatten();
    tracing::debug!(
        monitor = %monitor
            .as_ref()
            .and_then(|m| m.name())
            .map(String::as_str)
            .unwrap_or("-"),
        scale = monitor.as_ref().map(|m| m.scale_factor()),
        monitors = window.available_monitors().map(|m| m.len()).ok(),
        "悬浮窗位置"
    );
}

#[cfg(windows)]
pub fn create_ar(app: &AppHandle) -> tauri::Result<()> {
    use crate::ar::runtime::LABEL;

    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("ar.html".into()))
        .title("BAAA 地面 AR")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()?;
    Ok(())
}

/// Called on the window thread. Returns true only when the overlay can be sampled.
#[cfg(windows)]
pub fn set_ar_bounds(app: &AppHandle, bounds: Option<(i32, i32, i32, i32)>) -> bool {
    use crate::win32;

    let Some(window) = app.get_webview_window(crate::ar::runtime::LABEL) else {
        return false;
    };
    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let hwnd = hwnd.0;
    let before = win32::window_state(hwnd);
    let Some((x, y, width, height)) = bounds else {
        if before.is_some_and(win32::WindowState::shown) {
            win32::hide(hwnd);
        }
        return false;
    };
    let target = tauri::PhysicalPosition::new(x, y);
    let size = tauri::PhysicalSize::new(width as u32, height as u32);
    if before.is_some_and(win32::WindowState::healthy)
        && window
            .outer_position()
            .is_ok_and(|position| position == target)
        && window.outer_size().is_ok_and(|current| current == size)
    {
        return true;
    }
    let applied = win32::set_click_through(hwnd, true)
        && win32::set_bounds(hwnd, x, y, width, height)
        && win32::show_without_activating(hwnd);
    if !applied {
        win32::hide(hwnd);
    }
    applied
}

/// 主显示器右上角，留出一点边距。
fn default_position(window: &WebviewWindow) -> Option<LogicalPosition<f64>> {
    let monitor = window.primary_monitor().ok().flatten()?;
    let scale = monitor.scale_factor();
    let size = monitor.size().to_logical::<f64>(scale);
    let origin = monitor.position().to_logical::<f64>(scale);
    Some(LogicalPosition::new(
        origin.x + size.width - WIDTH - 24.0,
        origin.y + 80.0,
    ))
}

/// `via` 写进诊断日志，说明是谁要求的：快捷键、托盘、界面、提醒或启动。
pub fn set_visible(app: &AppHandle, visible: bool, via: &'static str) {
    app.state::<OverlayState>()
        .visible_requested
        .store(visible, Ordering::SeqCst);
    let handle = app.clone();
    if let Err(err) = app.run_on_main_thread(move || {
        // 已排队的显示请求不能盖过随后发出的隐藏请求。
        if handle
            .state::<OverlayState>()
            .visible_requested
            .load(Ordering::SeqCst)
            == visible
        {
            apply_visibility(&handle, visible, via);
        }
    }) {
        tracing::warn!(error = %err, "无法调度悬浮窗显示操作");
    }
}

/// 所有原生可见性操作都在窗口所属线程执行。
fn apply_visibility(app: &AppHandle, visible: bool, via: &'static str) {
    if !visible {
        apply_input_focus(app, false, true);
    }
    let Some(window) = app.get_webview_window(LABEL) else {
        app.state::<AppState>()
            .update_status(app, |s| s.overlay_visible = false);
        return;
    };
    // 显示前后各看一次前台程序，确认显示悬浮窗不抢游戏的焦点（验收清单的要求）
    #[cfg(windows)]
    let focus_before = (visible && tracing::enabled!(tracing::Level::DEBUG))
        .then(crate::win32::foreground_process_name);
    #[cfg(windows)]
    let observed = {
        if let Ok(mut recovery) = app.state::<OverlayState>().recovery.lock() {
            *recovery = recovery::Recovery::default();
        }
        match window.hwnd() {
            Ok(hwnd) => {
                let applied = if visible {
                    crate::win32::show_without_activating(hwnd.0)
                } else {
                    crate::win32::hide(hwnd.0)
                };
                if !applied {
                    tracing::warn!(requested = visible, via = %via, "悬浮窗显示操作未生效");
                }
                crate::win32::window_state(hwnd.0).is_some_and(crate::win32::WindowState::shown)
            }
            Err(err) => {
                tracing::warn!(error = %err, "取不到悬浮窗的窗口句柄");
                false
            }
        }
    };
    #[cfg(not(windows))]
    let observed = {
        if let Err(err) = if visible {
            window.show()
        } else {
            window.hide()
        } {
            tracing::warn!(error = %err, "悬浮窗显示操作失败");
        }
        window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false)
    };
    tracing::info!(requested = visible, visible = observed, via = %via, "悬浮窗显示状态");
    app.state::<AppState>()
        .update_status(app, |s| s.overlay_visible = observed);
    #[cfg(windows)]
    if let Some(before) = focus_before {
        check_focus_after_show(before);
    }
}

/// 每次只排一个主线程任务，等待它完成后再采样，避免界面忙时堆积恢复请求。
#[cfg(windows)]
fn watch_visibility(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let (done, completed) = tokio::sync::oneshot::channel();
            let handle = app.clone();
            if app
                .run_on_main_thread(move || {
                    let _ = done.send(maintain_visibility(&handle));
                })
                .is_err()
                || completed.await != Ok(true)
            {
                break;
            }
        }
    });
}

#[cfg(windows)]
fn maintain_visibility(app: &AppHandle) -> bool {
    let Some(window) = app.get_webview_window(LABEL) else {
        app.state::<AppState>()
            .update_status(app, |s| s.overlay_visible = false);
        return false;
    };
    let Ok(hwnd) = window.hwnd() else {
        app.state::<AppState>()
            .update_status(app, |s| s.overlay_visible = false);
        return false;
    };
    let before = crate::win32::window_state(hwnd.0);
    let overlay = app.state::<OverlayState>();
    let requested = overlay.visible_requested.load(Ordering::SeqCst);
    let reason = overlay.recovery.lock().ok().and_then(|mut recovery| {
        recovery.poll(
            std::time::Instant::now(),
            requested,
            crate::win32::foreground_context(),
            before.is_some_and(crate::win32::WindowState::healthy),
        )
    });
    if let Some(reason) = reason {
        let applied = crate::win32::show_without_activating(hwnd.0);
        if !applied {
            tracing::warn!(?reason, ?before, "恢复悬浮窗显示或置顶失败");
        } else if reason == recovery::Reason::WindowState {
            tracing::info!(?before, "已恢复悬浮窗显示与置顶");
        } else {
            tracing::debug!("切换窗口后重新置顶悬浮窗");
        }
    }
    let shown = crate::win32::window_state(hwnd.0).is_some_and(crate::win32::WindowState::shown);
    app.state::<AppState>()
        .update_status(app, |s| s.overlay_visible = shown);
    before.is_some()
}

/// 显示悬浮窗 0.3 秒后，看前台窗口是否还是显示之前的那个程序。
#[cfg(windows)]
fn check_focus_after_show(before: Option<String>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        let after = crate::win32::foreground_process_name();
        tracing::debug!(
            before = %before.as_deref().unwrap_or("-"),
            after = %after.as_deref().unwrap_or("-"),
            kept = before == after,
            "显示悬浮窗后的前台程序"
        );
    });
}

pub fn toggle_visible(app: &AppHandle, via: &'static str) {
    let visible = app
        .state::<OverlayState>()
        .visible_requested
        .load(Ordering::SeqCst);
    set_visible(app, !visible, via);
}

/// 锁定时鼠标穿透。不用 tao 的 `set_ignore_cursor_events`，原因见 `win32` 模块的说明。
fn apply_click_through(window: &WebviewWindow, locked: bool) {
    #[cfg(windows)]
    match window.hwnd() {
        Ok(hwnd) => {
            if !crate::win32::set_click_through(hwnd.0, locked) {
                tracing::warn!(locked, "设置悬浮窗鼠标穿透失败");
            }
        }
        Err(err) => tracing::warn!(error = %err, "取不到悬浮窗的窗口句柄"),
    }
    #[cfg(not(windows))]
    if let Err(err) = window.set_ignore_cursor_events(locked) {
        tracing::warn!(error = %err, "设置悬浮窗鼠标穿透失败");
    }
}

/// 设置穿透并开始或停止轮询鼠标。在主线程上调用。
fn apply_lock(app: &AppHandle, window: &WebviewWindow, locked: bool) {
    let pointer = Arc::clone(&app.state::<OverlayState>().pointer);
    let generation = {
        let Ok(mut p) = pointer.lock() else {
            return;
        };
        p.locked = locked;
        p.passthrough = locked;
        p.generation += 1;
        p.generation
    };
    apply_click_through(window, locked);
    let _ = window.emit_to(LABEL, LOCK_HOVER_EVENT, false);
    #[cfg(windows)]
    if locked {
        match window.hwnd() {
            Ok(hwnd) => watch_lock_button(app.clone(), pointer, hwnd.0 as isize, generation),
            Err(err) => tracing::warn!(error = %err, "取不到悬浮窗的窗口句柄"),
        }
    }
    #[cfg(not(windows))]
    let _ = generation;
}

/// 锁定期间每 40 毫秒看一次鼠标是否在锁按钮上，在上面时让窗口接收鼠标，
/// 离开后恢复穿透。改样式交给主线程做：样式变化的消息要由窗口所在的线程处理，
/// 在这里改会等主线程，而主线程可能正等着 `pointer` 这把锁。
#[cfg(windows)]
fn watch_lock_button(app: AppHandle, pointer: Arc<Mutex<Pointer>>, hwnd: isize, generation: u64) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(POLL_INTERVAL);
            let (hotspot, extra, passthrough, input_active) = match pointer.lock() {
                Ok(p) if p.locked && p.generation == generation => {
                    (p.hotspot, p.extra.clone(), p.passthrough, p.input_active)
                }
                _ => return,
            };
            let at = crate::win32::cursor_in_window(hwnd as *mut std::ffi::c_void);
            // 悬停样式只属于锁按钮；其它可点区域与输入模式只影响穿透。
            let over = hotspot.is_some_and(|h| at.is_some_and(|at| h.contains(at)));
            let over_extra = extra.iter().any(|h| at.is_some_and(|at| h.contains(at)));
            // 鼠标在热点上或输入模式开启时不穿透
            let wanted = !(input_active || over || over_extra);
            if wanted == passthrough {
                continue;
            }
            let pointer = Arc::clone(&pointer);
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                let Ok(mut p) = pointer.lock() else {
                    return;
                };
                if !p.locked || p.generation != generation || p.passthrough == wanted {
                    return;
                }
                crate::win32::set_passthrough(hwnd as *mut std::ffi::c_void, wanted);
                p.passthrough = wanted;
                drop(p);
                let _ = handle.emit_to(LABEL, LOCK_HOVER_EVENT, over);
            });
        }
    });
}

/// 悬浮窗页面报告锁按钮的位置（按钮不显示时为 `None`），以及锁定时同样要能点的其它区域。
pub fn set_hotspot(app: &AppHandle, hotspot: Option<Hotspot>, extra: Vec<Hotspot>) {
    if let Ok(mut p) = app.state::<OverlayState>().pointer.lock() {
        p.hotspot = hotspot;
        p.extra = extra;
    }
}

/// 切换悬浮窗的可逆输入焦点模式（仅在兵种速查等需要键盘输入时调用，退出时归还焦点给游戏）。
pub fn set_input_focus(app: &AppHandle, enabled: bool) -> tauri::Result<()> {
    let handle = app.clone();
    app.run_on_main_thread(move || {
        apply_input_focus(&handle, enabled, true);
    })
}

fn exit_input_focus_on_blur(app: &AppHandle) {
    let active = app
        .try_state::<OverlayState>()
        .and_then(|s| s.pointer.lock().ok().map(|p| p.input_active))
        .unwrap_or(false);
    if !active {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        apply_input_focus(&handle, false, false);
    });
}

fn apply_input_focus(app: &AppHandle, enabled: bool, restore_previous: bool) {
    let Some(overlay) = app.try_state::<OverlayState>() else {
        return;
    };
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let (locked, changed) = match overlay.pointer.lock() {
        Ok(mut p) => {
            let changed = p.input_active != enabled;
            p.input_active = enabled;
            if enabled {
                p.passthrough = false;
            } else if p.locked {
                p.passthrough = true;
            }
            (p.locked, changed)
        }
        Err(_) => return,
    };
    if !changed && !enabled {
        return;
    }
    #[cfg(windows)]
    if let Ok(hwnd) = window.hwnd() {
        if enabled {
            let prev = crate::win32::set_input_focus(hwnd.0, true, None);
            if let Ok(mut saved) = overlay.input_focus_prev.lock()
                && saved.is_none()
            {
                *saved = prev;
            }
        } else {
            let prev = overlay
                .input_focus_prev
                .lock()
                .ok()
                .and_then(|mut s| s.take());
            let target = restore_previous.then_some(prev).flatten();
            crate::win32::set_input_focus(hwnd.0, false, target);
            if locked {
                crate::win32::set_passthrough(hwnd.0, true);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, locked, restore_previous);
    }
}

pub fn set_locked(app: &AppHandle, locked: bool, via: &'static str) -> tauri::Result<()> {
    tracing::info!(locked, via = %via, "悬浮窗锁定状态");
    if let Some(window) = app.get_webview_window(LABEL) {
        apply_lock(app, &window, locked);
    }
    app.state::<AppState>()
        .update_status(app, |s| s.overlay_locked = locked);
    let overlay = app.state::<OverlayState>();
    if let Ok(mut settings) = overlay.settings.lock() {
        settings.locked = locked;
        save(app, *settings);
    }
    Ok(())
}

pub fn toggle_locked(app: &AppHandle, via: &'static str) {
    let locked = app.state::<AppState>().status().overlay_locked;
    if let Err(err) = set_locked(app, !locked, via) {
        tracing::warn!(error = %err, "切换悬浮窗锁定失败");
    }
}

/// 有提醒按时触发：按设置响铃、把隐藏的悬浮窗显示出来。闪烁由悬浮窗页面自己处理。
pub fn on_alert(app: &AppHandle, ui: &BTreeMap<String, serde_json::Value>) {
    let alerts: AlertSettings = read(ui, ALERTS_KEY);
    tracing::info!(
        sound = alerts.sound,
        show_overlay = alerts.show_overlay,
        "提醒响应"
    );
    if alerts.show_overlay {
        set_visible(app, true, "提醒");
    }
    #[cfg(windows)]
    if alerts.sound {
        // 与原型相同的提示音：1050 Hz，两声
        std::thread::spawn(|| {
            crate::win32::beep(1050, 180);
            std::thread::sleep(Duration::from_millis(120));
            crate::win32::beep(1050, 180);
        });
    }
}

/// 己方战机冷却结束：按提醒设置响一声（比到点提醒高、短，听得出不是同一件事）。
/// “××就绪”的浮字由悬浮窗页面自己显示。
pub fn on_air_ready(app: &AppHandle) {
    #[cfg(windows)]
    {
        let snapshot = app.state::<AppState>().engine.snapshot();
        if read::<Appearance>(&snapshot.ui, APPEARANCE_KEY).air_prediction_enabled
            && read::<AlertSettings>(&snapshot.ui, ALERTS_KEY).sound
        {
            std::thread::spawn(|| {
                crate::win32::beep(1320, 110);
                std::thread::sleep(Duration::from_millis(50));
                crate::win32::beep(1760, 150);
            });
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

fn snap_enabled(app: &AppHandle) -> bool {
    let snapshot = app.state::<AppState>().engine.snapshot();
    read::<Appearance>(&snapshot.ui, APPEARANCE_KEY).snap_edges
}

fn cover_enabled(app: &AppHandle) -> bool {
    let snapshot = app.state::<AppState>().engine.snapshot();
    read::<Appearance>(&snapshot.ui, APPEARANCE_KEY).cover_top_hud
}

pub fn air_prediction_enabled(app: &AppHandle) -> bool {
    let snapshot = app.state::<AppState>().engine.snapshot();
    read::<Appearance>(&snapshot.ui, APPEARANCE_KEY).air_prediction_enabled
}

pub fn l1_adjutant_enabled(app: &AppHandle) -> bool {
    let snapshot = app.state::<AppState>().engine.snapshot();
    read::<ComplianceSettings>(&snapshot.ui, COMPLIANCE_KEY).l1_own_hud_adjutant
}

pub fn l2_enemy_scan_enabled(app: &AppHandle) -> bool {
    let snapshot = app.state::<AppState>().engine.snapshot();
    read::<ComplianceSettings>(&snapshot.ui, COMPLIANCE_KEY).l2_enemy_marker_scan
}

pub fn get_cover(app: &AppHandle) -> HudCover {
    app.try_state::<OverlayState>()
        .and_then(|s| s.cover_view.lock().ok().map(|v| *v))
        .unwrap_or_default()
}

#[cfg(any(windows, test))]
fn hud_cover_size(client_width: i32, client_height: i32) -> (i32, i32) {
    let scale = f64::from(client_height) / f64::from(crate::battle::hud::BASE_HEIGHT);
    let width = (NATIVE_HUD_WIDTH_1600 * scale).round() as i32;
    let height = (f64::from(crate::battle::hud::BASE_ROWS) * scale).round() as i32;
    (
        width.max(360).min(client_width),
        height.max(96).min(client_height / 4),
    )
}

/// 同步顶部原版 HUD 覆盖模式：通知页面按原版计分栏的宽度排成紧凑横条并自动 100% 不透明；
/// 首次读到计分栏且用户没有手动拖动过时，放到游戏顶部正中覆盖原版计分栏一次，之后完全自由拖动。
pub fn sync_top_hud_cover(app: &AppHandle, battle_visible: bool) {
    let Some(overlay) = app.try_state::<OverlayState>() else {
        return;
    };
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let active = battle_visible && cover_enabled(app);
    #[cfg(windows)]
    let rect = if active {
        crate::win32::game_client_screen_rect().map(|(gx, gy, gw, gh)| {
            let (width, height) = hud_cover_size(gw, gh);
            (gx + (gw - width) / 2, gy, width, height)
        })
    } else {
        None
    };
    #[cfg(not(windows))]
    let rect: Option<(i32, i32, i32, i32)> = None;

    let dpr = window.scale_factor().unwrap_or(1.0).max(0.5);
    let next_view = match rect {
        Some((_, _, width, height)) => HudCover {
            active: true,
            width: f64::from(width) / dpr,
            height: f64::from(height) / dpr,
        },
        None => HudCover::default(),
    };

    let view_changed = overlay
        .cover_view
        .lock()
        .map(|mut v| {
            let changed = *v != next_view;
            *v = next_view;
            changed
        })
        .unwrap_or(false);

    if view_changed {
        let _ = window.emit_to(LABEL, COVER_EVENT, next_view);
    }

    if let Some((x, y, width, height)) = rect {
        if !overlay.cover_user_moved.load(Ordering::SeqCst)
            && !overlay.cover_placed_once.swap(true, Ordering::SeqCst)
        {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                let Some(window) = handle.get_webview_window(LABEL) else {
                    return;
                };
                let h = window
                    .outer_size()
                    .map(|s| (s.height as i32).max(height))
                    .unwrap_or(height);
                #[cfg(windows)]
                if let Ok(hwnd) = window.hwnd() {
                    crate::win32::set_bounds(hwnd.0, x, y, width, h);
                }
            });
        }
    } else {
        overlay.cover_placed_once.store(false, Ordering::SeqCst);
    }
}

/// 窗口的位置大小与它所在显示器的工作区（去掉任务栏），物理像素。
fn geometry(window: &WebviewWindow) -> Option<(snap::Rect, snap::Rect)> {
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    let monitor = window.current_monitor().ok().flatten()?;
    let area = monitor.work_area();
    Some((
        snap::Rect {
            x: position.x,
            y: position.y,
            width: i32::try_from(size.width).ok()?,
            height: i32::try_from(size.height).ok()?,
        },
        snap::Rect {
            x: area.position.x,
            y: area.position.y,
            width: i32::try_from(area.size.width).ok()?,
            height: i32::try_from(area.size.height).ok()?,
        },
    ))
}

/// 离工作区边缘不远时贴过去。
fn snap_to_edges(app: &AppHandle) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    let (Some((rect, area)), Ok(scale)) = (geometry(&window), window.scale_factor()) else {
        return;
    };
    let distance = (SNAP_DISTANCE * scale).round() as i32;
    let (x, y) = snap::snap(rect, area, distance);
    if (x, y) == (rect.x, rect.y) {
        return;
    }
    tracing::debug!(dx = x - rect.x, dy = y - rect.y, "悬浮窗贴边");
    if let Err(err) = window.set_position(PhysicalPosition::new(x, y)) {
        tracing::warn!(error = %err, "悬浮窗贴边失败");
    }
}

pub(crate) fn tooltip_open(window: &WebviewWindow) -> bool {
    window.label() == LABEL
        && window
            .try_state::<OverlayState>()
            .is_some_and(|state| state.tooltip_top.lock().expect("悬浮窗提示位置").is_some())
}

/// 页面按内容报告的大小，逻辑像素。开启吸附边缘时，位置和大小一起算、一次改完：
/// 贴着下边展开时窗口不会先往下长再跳回来。
pub fn fit(
    app: &AppHandle,
    width: f64,
    height: f64,
    tooltip_top: Option<f64>,
) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(LABEL) else {
        return Ok(());
    };
    let logical = LogicalSize::new(width, height);
    let overlay = app.state::<OverlayState>();
    let previous = std::mem::replace(
        &mut *overlay.tooltip_top.lock().expect("悬浮窗提示位置"),
        tooltip_top,
    );
    let tooltip_resize = previous.is_some() || tooltip_top.is_some();
    let geometry = (tooltip_resize || snap_enabled(app))
        .then(|| geometry(&window))
        .flatten();
    let Some((rect, area)) = geometry else {
        return window.set_size(logical);
    };
    let size: PhysicalSize<i32> = logical.to_physical(window.scale_factor()?);
    let (x, y) = if tooltip_resize {
        let scale = window.scale_factor()?;
        let shift = (previous.unwrap_or_default() * scale).round() as i32
            - (tooltip_top.unwrap_or_default() * scale).round() as i32;
        (
            rect.x,
            (rect.y + shift).clamp(area.y, (area.y + area.height - size.height).max(area.y)),
        )
    } else {
        snap::resize(rect, size.width, size.height, area)
    };
    #[cfg(windows)]
    {
        let hwnd = window.hwnd()?;
        if !crate::win32::set_bounds(hwnd.0, x, y, size.width, size.height) {
            tracing::warn!("调整悬浮窗大小失败");
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        window.set_size(size)?;
        window.set_position(PhysicalPosition::new(x, y))
    }
}

/// 拖动会连续产生很多移动事件。停下一会儿、鼠标键都松开以后按设置贴边。
fn schedule_snap(app: &AppHandle) {
    let overlay = app.state::<OverlayState>();
    let ticket = overlay.moves.fetch_add(1, Ordering::SeqCst) + 1;
    let moves = Arc::clone(&overlay.moves);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let superseded = || moves.load(Ordering::SeqCst) != ticket;
        tokio::time::sleep(SNAP_DELAY).await;
        if superseded() {
            return;
        }
        if snap_enabled(&app)
            && app
                .state::<OverlayState>()
                .tooltip_top
                .lock()
                .expect("悬浮窗提示位置")
                .is_none()
        {
            // 拖动时按住鼠标不动不会产生移动事件，等松手再贴边
            #[cfg(windows)]
            while crate::win32::mouse_button_down() {
                tokio::time::sleep(POLL_INTERVAL).await;
                if superseded() {
                    return;
                }
            }
            snap_to_edges(&app);
        }
    });
}

fn save(app: &AppHandle, settings: WindowSettings) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(value) = serde_json::to_value(settings) else {
            return;
        };
        let engine = &app.state::<AppState>().engine;
        if let Err(err) = engine.set_ui_setting(WINDOW_KEY, value).await {
            tracing::warn!(error = %err, "保存悬浮窗锁定状态失败");
        }
    });
}

#[cfg(test)]
mod appearance_tests {
    use super::*;

    #[test]
    fn hud_cover_fits_small_clients_and_scales_to_4k() {
        assert_eq!(hud_cover_size(640, 360), (360, 90));
        assert_eq!(hud_cover_size(640, 383), (360, 95));
        assert_eq!(hud_cover_size(640, 384), (360, 96));
        assert_eq!(hud_cover_size(2560, 1600), (932, 172));
        assert_eq!(hud_cover_size(3840, 2160), (1258, 232));
    }

    #[test]
    fn air_prediction_requires_explicit_opt_in() {
        let mut ui = BTreeMap::new();
        assert!(!read::<Appearance>(&ui, APPEARANCE_KEY).air_prediction_enabled);
        ui.insert(
            APPEARANCE_KEY.into(),
            serde_json::json!({ "airMinimized": false }),
        );
        assert!(!read::<Appearance>(&ui, APPEARANCE_KEY).air_prediction_enabled);
        ui.insert(
            APPEARANCE_KEY.into(),
            serde_json::json!({ "airPredictionEnabled": true }),
        );
        assert!(read::<Appearance>(&ui, APPEARANCE_KEY).air_prediction_enabled);
    }

    #[test]
    fn compliance_defaults_keep_l1_and_l2_disabled() {
        let mut ui = BTreeMap::new();
        let def = read::<ComplianceSettings>(&ui, COMPLIANCE_KEY);
        assert!(def.l0_offline_tools);
        assert!(!def.l1_own_hud_adjutant);
        assert!(!def.l2_enemy_marker_scan);
        ui.insert(
            COMPLIANCE_KEY.into(),
            serde_json::json!({ "l1OwnHudAdjutant": true }),
        );
        let l1_only = read::<ComplianceSettings>(&ui, COMPLIANCE_KEY);
        assert!(l1_only.l1_own_hud_adjutant);
        assert!(!l1_only.l2_enemy_marker_scan);
    }
}
