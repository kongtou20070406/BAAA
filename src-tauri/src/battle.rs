//! 对局中的战况：定时读游戏顶部的计分 HUD，算出击杀差、占点分走势和提示，发给悬浮窗。
//!
//! 游戏日志里没有实时比分，回放要赛后才有，所以对局中只能看画面。这里只向系统要游戏窗口的
//! 画面（与截图工具相同），不读写游戏进程。HUD 不在画面上时什么都不发，悬浮窗照常显示胜率；
//! 比赛进行中 HUD 被单位卡片或菜单挡住时，按规则把上一次读数往后推算，并标明是推算值。

pub mod hud;
pub mod model;
#[cfg(any(windows, test))]
mod ownership;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

pub use model::BattleStatus;

/// 战况事件：载荷是 [`BattleStatus`]，HUD 消失后发一次 `null`。前端的对应定义在 `src/shared/battle.ts`。
pub const BATTLE_EVENT: &str = "bax://battle";

/// A newly opened webview can join a paused replay between identical HUD readings.
#[derive(Default)]
pub struct Latest(Mutex<Option<BattleStatus>>);

impl Latest {
    pub fn snapshot(&self) -> Option<BattleStatus> {
        self.0.lock().ok()?.clone()
    }
}

fn publish(app: &AppHandle, status: Option<&BattleStatus>) {
    if let Ok(mut latest) = app.state::<Latest>().0.lock() {
        *latest = status.cloned();
    }
    let _ = app.emit(BATTLE_EVENT, status);
}

/// 界面设置里的开关：`{"enabled": false}` 时不读画面。
pub const SETTINGS_KEY: &str = "ui.battle";

/// 读到 HUD 时每秒两次：占点分每秒变一次，击杀值的每次跳变要尽量分开看（空军计时靠它认飞机）。
const ACTIVE_POLL: Duration = Duration::from_millis(500);
/// 没读到时放慢，游戏在菜单里或没开时几乎不占资源。
const IDLE_POLL: Duration = Duration::from_secs(3);
/// 连续这么多次读不到才算 HUD 消失：切换镜头、弹出菜单时会短暂读不到。
const MISSES_BEFORE_CLEAR: u32 = 12;
/// 比赛确实在进行时，HUD 被单位卡片、菜单挡住也继续显示，数值按规则推算；最多推算这么久。
const HOLD_LIMIT: Duration = Duration::from_secs(300);
/// 读不到的头几秒不动画面，之后才换成推算值并标出来。
const ESTIMATE_AFTER_MISSES: u32 = 4;

#[derive(Default)]
struct Reader {
    #[cfg(windows)]
    maps: ownership::runtime::Cache,
}

/// 一次截图同时供计分、地图占点和可选空军识别使用。
#[cfg(windows)]
fn read_once(
    app: &AppHandle,
    reader: &mut Reader,
    capture_air: bool,
) -> Option<(model::Reading, model::ObjectiveStates)> {
    let snapshot = app
        .try_state::<crate::app::AppState>()
        .map(|state| state.engine.snapshot());
    let registered = snapshot
        .as_ref()
        .and_then(|snapshot| crate::map_assets::active_map(snapshot))
        .and_then(|active| Some((reader.maps.get(app, active.name)?, active.layout)));
    let rows = if capture_air || registered.is_some() {
        hud::BASE_HEIGHT
    } else {
        hud::CAPTURE_ROWS
    };
    let shot = crate::win32::capture_game_top(rows)?;
    let complete = shot.height == shot.client_height;
    if capture_air && complete {
        crate::air::observe_frame(
            app,
            &crate::air::screen::Frame {
                width: shot.width,
                height: shot.height,
                bgra: &shot.bgra,
            },
        );
    }
    let (reading, counts) =
        hud::read_client(shot.width, shot.height, shot.client_height, &shot.bgra)?;
    let states = registered
        .filter(|_| complete)
        .and_then(|(map, preferred)| {
            let counts = counts?;
            let frame = ownership::Frame {
                width: shot.width,
                height: shot.height,
                bgra: &shot.bgra,
            };
            Some(map.resolve(counts, Some(&preferred), &frame))
        })
        .unwrap_or_default();
    Some((reading, states))
}

#[cfg(not(windows))]
fn read_once(
    _app: &AppHandle,
    _reader: &mut Reader,
    _capture_air: bool,
) -> Option<(model::Reading, model::ObjectiveStates)> {
    None
}

fn enabled(app: &AppHandle) -> bool {
    app.try_state::<crate::app::AppState>()
        .map(|state| {
            state
                .engine
                .snapshot()
                .ui
                .get(SETTINGS_KEY)
                .and_then(|value| value.get("enabled"))
                .and_then(|value| value.as_bool())
                != Some(false)
        })
        .unwrap_or(true)
}

/// 引擎是否认为本机正连着一场进行中的比赛（部署或对局阶段）。
fn in_match(app: &AppHandle) -> bool {
    use bax_core::{Connection, Phase};
    use tauri::Manager;
    app.try_state::<crate::app::AppState>()
        .and_then(|state| {
            let snapshot = state.engine.snapshot();
            let current = snapshot.current.as_ref()?;
            Some(
                current.connection == Connection::Connected
                    && matches!(current.phase, Phase::Deployment | Phase::InBattle),
            )
        })
        .unwrap_or(false)
}

/// 启动后台线程。读画面是阻塞调用，放在独立线程里，不占异步运行时。
pub fn start(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("bax-battle".into())
        .spawn(move || {
            let mut reader = Reader::default();
            let mut shown_objectives = model::ObjectiveStates::new();
            // 已经发给悬浮窗的读数和读到它的时刻，以及一次还没被认可的突变。
            let mut shown: Option<(model::Reading, Instant)> = None;
            let mut doubted: Option<model::Reading> = None;
            let (mut misses, mut reads, mut rejected, mut estimated) = (0u32, 0u64, 0u64, 0u64);
            loop {
                std::thread::sleep(if shown.is_some() {
                    ACTIVE_POLL
                } else {
                    IDLE_POLL
                });
                let predict_air = crate::overlay::air_prediction_enabled(&app);
                let own_adjutant = crate::overlay::l1_adjutant_enabled(&app);
                let capture_air_hud = predict_air || own_adjutant;
                let reading = if enabled(&app) {
                    read_once(
                        &app,
                        &mut reader,
                        capture_air_hud && shown.is_some() && in_match(&app),
                    )
                } else {
                    None
                };
                let Some((reading, objectives)) = reading else {
                    if let Some((last, at)) = shown {
                        misses += 1;
                        if !shown_objectives.is_empty() {
                            // Ownership must describe a visible frame; clear it on the first miss.
                            shown_objectives.clear();
                            let mut status = model::status(last);
                            status.stale_secs = at.elapsed().as_secs().max(1) as u32;
                            publish(&app, Some(&status));
                        }
                        let hold = in_match(&app) && at.elapsed() < HOLD_LIMIT;
                        if !hold && misses >= MISSES_BEFORE_CLEAR {
                            tracing::info!(
                                reads,
                                rejected,
                                estimated,
                                "计分 HUD 不在画面上，停止显示战况"
                            );
                            publish(&app, None);
                            crate::overlay::sync_top_hud_cover(&app, false);
                            (shown, doubted) = (None, None);
                            (misses, reads, rejected, estimated) = (0, 0, 0, 0);
                        } else if hold && misses >= ESTIMATE_AFTER_MISSES {
                            if misses == ESTIMATE_AFTER_MISSES {
                                tracing::info!("计分 HUD 被挡住，按规则推算战况");
                            }
                            let secs = at.elapsed().as_secs() as u32;
                            let mut status = model::status(model::advance(last, secs));
                            status.stale_secs = secs.max(1);
                            estimated += 1;
                            publish(&app, Some(&status));
                        }
                    }
                    continue;
                };
                misses = 0;
                reads += 1;
                // 与上一次接不上的读数先存疑；下一次读数接得上它，说明画面确实跳了（例如拖动回放）。
                // HUD 被挡了一阵之后，拿按规则推算到现在的读数来比。
                let accepted = match (&shown, &doubted) {
                    (None, _) => true,
                    (Some((previous, at)), _)
                        if model::follows(previous, &reading)
                            || model::follows(
                                &model::advance(*previous, at.elapsed().as_secs() as u32),
                                &reading,
                            ) =>
                    {
                        true
                    }
                    (_, Some(earlier)) if model::follows(earlier, &reading) => true,
                    _ => false,
                };
                if !accepted {
                    rejected += 1;
                    tracing::debug!(?reading, "读数与上一次接不上，暂不采用");
                    doubted = Some(reading);
                    continue;
                }
                doubted = None;
                if capture_air_hud && let Some((previous, _)) = &shown {
                    crate::air::observe(&app, previous, &reading);
                }
                crate::overlay::sync_top_hud_cover(&app, true);
                let was_estimating = shown.is_some_and(|(_, at)| at.elapsed() >= ACTIVE_POLL * 2);
                if shown.is_some_and(|(last, _)| last == reading)
                    && objectives == shown_objectives
                    && !was_estimating
                {
                    shown = Some((reading, Instant::now()));
                    continue;
                }
                if shown.is_none() {
                    tracing::info!(remaining = reading.remaining, "读到计分 HUD，开始显示战况");
                }
                let mut status = model::status(reading);
                status.objective_states = objectives;
                publish(&app, Some(&status));
                shown_objectives = status.objective_states;
                shown = Some((reading, Instant::now()));
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "无法启动战况线程");
    }
}
