//! 全局快捷键：悬浮窗显隐/锁定 + 战术辅助抽屉与被动雷达节拍器（全为独立快捷键，零内存读取、零 SendInput）。

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

use crate::app::AppState;
use crate::overlay;

/// 快捷键设置。前端的对应定义在 `src/shared/settings.ts`。
pub const SETTINGS_KEY: &str = "ui.hotkeys";
/// 战术快捷键发给悬浮窗的轻量动作事件。
pub const OVERLAY_ACTION_EVENT: &str = "bax://overlay-action";
const AR_TOGGLE_HOTKEY: &str = "Ctrl+Alt+G";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Hotkeys {
    toggle_overlay: String,
    toggle_lock: String,
    toggle_unit_lookup: String,
    toggle_map_brief: String,
    trigger_radar_pacer: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Hotkeys {
            toggle_overlay: "Ctrl+Alt+B".to_owned(),
            toggle_lock: "Ctrl+Alt+L".to_owned(),
            toggle_unit_lookup: "Ctrl+Alt+U".to_owned(),
            toggle_map_brief: "Ctrl+Alt+M".to_owned(),
            trigger_radar_pacer: "Ctrl+Alt+R".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    ToggleOverlay,
    ToggleLock,
    ToggleUnitLookup,
    ToggleMapBrief,
    TriggerRadarPacer,
    ToggleAr,
}

/// 当前注册成功的快捷键。
#[derive(Debug, Default)]
pub struct HotkeyState {
    bound: Mutex<Vec<(Shortcut, Action)>>,
}

/// 按设置重新注册全部快捷键，把失败的原因写进外壳状态。
pub fn apply(app: &AppHandle, ui: &BTreeMap<String, serde_json::Value>) {
    let hotkeys: Hotkeys = ui
        .get(SETTINGS_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    let shortcuts = app.global_shortcut();
    if let Err(err) = shortcuts.unregister_all() {
        tracing::warn!(error = %err, "注销快捷键失败");
    }

    let mut bound = Vec::new();
    let mut errors = Vec::new();
    for (action, text, name) in [
        (Action::ToggleAr, AR_TOGGLE_HOTKEY, "地面 AR 点位"),
        (
            Action::ToggleOverlay,
            hotkeys.toggle_overlay.as_str(),
            "显示/隐藏悬浮窗",
        ),
        (
            Action::ToggleLock,
            hotkeys.toggle_lock.as_str(),
            "锁定/解锁悬浮窗",
        ),
        (
            Action::ToggleUnitLookup,
            hotkeys.toggle_unit_lookup.as_str(),
            "兵种光学/互见速查",
        ),
        (
            Action::ToggleMapBrief,
            hotkeys.toggle_map_brief.as_str(),
            "地图点位与地形速查",
        ),
        (
            Action::TriggerRadarPacer,
            hotkeys.trigger_radar_pacer.as_str(),
            "防空雷达反辐射节拍器",
        ),
    ] {
        if action == Action::ToggleAr && !(cfg!(windows) && crate::ar::runtime::opted_in(ui)) {
            continue;
        }
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let shortcut = match text.parse::<Shortcut>() {
            Ok(shortcut) => shortcut,
            Err(err) => {
                errors.push(format!("{name}：无法识别“{text}”（{err}）"));
                continue;
            }
        };
        if bound.iter().any(|(s, _)| *s == shortcut) {
            errors.push(format!("{name}：“{text}”与另一个快捷键重复"));
            continue;
        }
        match shortcuts.register(shortcut) {
            Ok(()) => {
                tracing::info!(action = %name, shortcut = %text, "快捷键已注册");
                bound.push((shortcut, action));
            }
            // 最常见的原因是被别的程序占用了
            Err(err) => errors.push(format!(
                "{name}：“{text}”注册失败，可能已被其他程序占用（{err}）"
            )),
        }
    }

    for error in &errors {
        tracing::warn!(reason = %error, "快捷键不可用");
    }
    if let Ok(mut state) = app.state::<HotkeyState>().bound.lock() {
        *state = bound;
    }
    app.state::<AppState>()
        .update_status(app, |s| s.hotkey_errors = errors);
}

fn dispatch_overlay_action(app: &AppHandle, action: &'static str) {
    if !app.state::<AppState>().status().overlay_visible {
        // 不激活窗口，避免独占全屏下抢焦点
        overlay::set_visible(app, true, "战术快捷键");
    }
    let _ = app.emit_to(overlay::LABEL, OVERLAY_ACTION_EVENT, action);
}

/// 全局快捷键插件的回调。
pub fn handle(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state != ShortcutState::Pressed {
        return;
    }
    let action = app
        .state::<HotkeyState>()
        .bound
        .lock()
        .ok()
        .and_then(|bound| {
            bound
                .iter()
                .find(|(s, _)| s == shortcut)
                .map(|(_, action)| *action)
        });
    match action {
        Some(Action::ToggleOverlay) => overlay::toggle_visible(app, "快捷键"),
        Some(Action::ToggleLock) => overlay::toggle_locked(app, "快捷键"),
        Some(Action::ToggleUnitLookup) => dispatch_overlay_action(app, "unit-lookup"),
        Some(Action::ToggleMapBrief) => dispatch_overlay_action(app, "map-brief"),
        Some(Action::TriggerRadarPacer) => dispatch_overlay_action(app, "radar-pacer"),
        Some(Action::ToggleAr) => crate::ar::runtime::toggle(app),
        None => {}
    }
}
