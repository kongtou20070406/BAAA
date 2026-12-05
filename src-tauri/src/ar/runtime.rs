use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

use bax_core::MatchId;
use bax_engine::Snapshot;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::app::AppState;
use crate::map_assets::map_key;

pub const LABEL: &str = "ar";
const OPT_IN_KEY: &str = "ui.compliance";
const APPEARANCE_KEY: &str = "ui.overlay";
const DEFAULT_OPACITY: f32 = 0.82;

pub fn opted_in(ui: &BTreeMap<String, Value>) -> bool {
    ui.get(OPT_IN_KEY)
        .and_then(|value| value["arGroundOverlay"].as_bool())
        == Some(true)
}

fn opacity(ui: &BTreeMap<String, Value>) -> f32 {
    ui.get(APPEARANCE_KEY)
        .and_then(|value| value["arOpacity"].as_f64())
        .map_or(DEFAULT_OPACITY, |value| value.clamp(0.4, 1.0) as f32)
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ScenePin {
    id: String,
    kind: String,
    label: String,
    tag: Option<String>,
    priority: f32,
    x: f32,
    z: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Scene {
    slug: Option<String>,
    phase: u8,
    pins: Vec<ScenePin>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            slug: None,
            phase: 1,
            pins: Vec::new(),
        }
    }
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && slug.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn valid_text(text: &str, max_bytes: usize) -> bool {
    !text.trim().is_empty() && text.len() <= max_bytes && !text.chars().any(char::is_control)
}

impl Scene {
    fn validate(&self) -> Result<(), String> {
        if !(1..=3).contains(&self.phase)
            || self.slug.as_deref().is_some_and(|slug| !valid_slug(slug))
            || self.pins.len() > 128
            || (self.slug.is_none() && !self.pins.is_empty())
        {
            return Err("无效的 AR 场景".into());
        }
        let mut ids = HashSet::new();
        for pin in &self.pins {
            if !valid_text(&pin.id, 128)
                || !matches!(
                    pin.kind.as_str(),
                    "own_recon" | "own_aa" | "enemy_recon" | "enemy_aa" | "capture_priority"
                )
                || !valid_text(&pin.label, 256)
                || pin.tag.as_deref().is_some_and(|tag| !valid_text(tag, 128))
                || !pin.priority.is_finite()
                || !pin.x.is_finite()
                || !pin.z.is_finite()
                || !ids.insert(&pin.id)
            {
                return Err("无效的 AR 点位".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MatchContext {
    id: MatchId,
    map: String,
    layout: String,
    replay: bool,
    log_file: Option<String>,
}

fn match_context(snapshot: &Snapshot) -> Option<MatchContext> {
    if !snapshot.log.ready || snapshot.log.error.is_some() {
        return None;
    }
    // Replay is authoritative while present. An unknown replay map must not fall
    // through to a previous battle, even when their match IDs happen to coincide.
    let active = crate::map_assets::active_map(snapshot)?;
    let map = map_key(active.name);
    (!map.is_empty()).then_some(MatchContext {
        id: active.id,
        map,
        layout: active.layout,
        replay: active.replay,
        log_file: snapshot.log.file.clone(),
    })
}

#[derive(Debug, Default)]
struct State {
    open: bool,
    visibility_revision: u64,
    pin_revision: u64,
    scene: Scene,
    scene_match: Option<MatchContext>,
}

impl State {
    fn toggle(&mut self, enabled: bool) {
        self.set_open(enabled && !self.open);
    }

    fn set_open(&mut self, open: bool) {
        if self.open != open {
            self.open = open;
            self.visibility_revision += 1;
        }
    }

    fn set_scene(&mut self, scene: Scene, context: Option<MatchContext>) {
        if self.scene.pins != scene.pins {
            self.pin_revision += 1;
        }
        self.scene = scene;
        self.scene_match = context;
    }

    fn matches_context(&self, live: &MatchContext, slug: &str, visibility_revision: u64) -> bool {
        self.open
            && self.visibility_revision == visibility_revision
            && self.scene_match.as_ref() == Some(live)
            && self.scene.slug.as_deref() == Some(slug)
    }
}

#[derive(Debug, Default)]
pub struct Runtime(Mutex<State>);

pub fn toggle(app: &AppHandle) {
    #[cfg(windows)]
    if let Some(runtime) = app.try_state::<Runtime>() {
        let enabled = opted_in(&app.state::<AppState>().engine.snapshot().ui);
        let opening = if let Ok(mut state) = runtime.0.lock() {
            state.toggle(enabled);
            state.open
        } else {
            false
        };
        if opening && app.get_webview_window(LABEL).is_none() {
            let handle = app.clone();
            // As with the main window, WebView2 creation needs the synchronous shortcut
            // callback to return. Serialize repeated presses without holding scene state.
            static CREATING: Mutex<()> = Mutex::new(());
            tauri::async_runtime::spawn_blocking(move || {
                let Ok(_creating) = CREATING.lock() else {
                    return;
                };
                if handle.get_webview_window(LABEL).is_none()
                    && handle
                        .state::<Runtime>()
                        .0
                        .lock()
                        .is_ok_and(|state| state.open)
                    && let Err(error) = crate::overlay::create_ar(&handle)
                {
                    tracing::warn!(%error, "无法创建 AR 窗口");
                    if let Ok(mut state) = handle.state::<Runtime>().0.lock() {
                        state.set_open(false);
                    }
                }
            });
        }
    }
    #[cfg(not(windows))]
    let _ = app;
}

pub fn set_scene(
    app: &AppHandle,
    caller: &str,
    slug: Option<String>,
    phase: u8,
    pins: Vec<ScenePin>,
) -> Result<(), String> {
    if caller != LABEL {
        return Err("只有 AR 窗口可以更新场景".into());
    }
    let scene = Scene { slug, phase, pins };
    scene.validate()?;
    let context = match_context(&app.state::<AppState>().engine.snapshot());
    app.state::<Runtime>()
        .0
        .lock()
        .map_err(|_| "AR 状态不可用")?
        .set_scene(scene, context);
    Ok(())
}

pub fn settings_changed(app: &AppHandle, ui: &BTreeMap<String, Value>) {
    if !opted_in(ui)
        && let Ok(mut state) = app.state::<Runtime>().0.lock()
    {
        state.set_open(false);
    }
}

pub fn start(app: &AppHandle) {
    app.manage(Runtime::default());
    #[cfg(windows)]
    windows::start(app);
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Frame {
    locked: bool,
    phase: u8,
    opacity: f32,
    overlay_open: bool,
    pins: Vec<ProjectedPin>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct ProjectedPin {
    id: String,
    kind: String,
    label: String,
    tag: Option<String>,
    priority: f32,
    u: f32,
    v: f32,
    depth: f32,
    scale: f32,
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};
    use tauri::{Emitter, EventTarget};
    use tokio::sync::oneshot;

    use crate::ar::{ArMap, Solver};
    use crate::{overlay, win32};

    const EVENT: &str = "bax://ar-frame";
    const ACTIVE: Duration = Duration::from_millis(56);
    const IDLE: Duration = Duration::from_millis(150);
    const MAX_AGE: Duration = Duration::from_millis(145);
    const MAP_RETRY: Duration = Duration::from_secs(3);

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct GameWindow {
        hwnd: usize,
        bounds: (i32, i32, i32, i32),
    }

    fn foreground_game() -> Option<GameWindow> {
        let (hwnd, [left, top, right, bottom]) = win32::foreground_context();
        let (x, y, width, height) = win32::game_client_screen_rect()?;
        if hwnd == 0
            || x < left
            || y < top
            || x.checked_add(width)? > right
            || y.checked_add(height)? > bottom
        {
            return None;
        }
        let process = win32::foreground_process_name()?;
        if !["BrokenArrow.exe", "Broken_Arrow.exe", "Broken Arrow.exe"]
            .iter()
            .any(|name| process.eq_ignore_ascii_case(name))
            || win32::foreground_context().0 != hwnd
        {
            return None;
        }
        Some(GameWindow {
            hwnd,
            bounds: (x, y, width, height),
        })
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Context {
        visibility_revision: u64,
        live: MatchContext,
        game: GameWindow,
        slug: String,
    }

    struct Sample {
        started: Instant,
        pin_revision: u64,
        pins: Option<Vec<ProjectedPin>>,
    }

    impl Sample {
        fn frame_pins(&self, current_revision: u64, now: Instant) -> Option<&[ProjectedPin]> {
            if now.duration_since(self.started) > MAX_AGE {
                return None;
            }
            let pins = self.pins.as_deref()?;
            // Pose is still locked, but the webview must replace its old pins immediately.
            Some(if self.pin_revision == current_revision {
                pins
            } else {
                &[]
            })
        }
    }

    struct Job {
        epoch: u64,
        context: Context,
        pin_revision: u64,
        done: oneshot::Sender<Sample>,
    }

    enum Work {
        Sample(Job),
        Reset,
    }

    fn current_context(app: &AppHandle) -> Option<Context> {
        let runtime = app.state::<Runtime>();
        let (visibility_revision, slug, bound_match) = {
            let state = runtime.0.lock().ok()?;
            if !state.open {
                return None;
            }
            (
                state.visibility_revision,
                state.scene.slug.clone()?,
                state.scene_match.clone()?,
            )
        };
        let snapshot = app.state::<AppState>().engine.snapshot();
        if !opted_in(&snapshot.ui) {
            return None;
        }
        let live = match_context(&snapshot)?;
        if bound_match != live || map_key(&slug) != live.map {
            return None;
        }
        Some(Context {
            visibility_revision,
            live,
            game: foreground_game()?,
            slug,
        })
    }

    fn load_map(app: &AppHandle, slug: &str, layout: &str) -> Result<ArMap, String> {
        if !valid_slug(slug) {
            return Err("无效的 AR 地图标识".into());
        }
        let base = format!("replay-maps/{slug}");
        ArMap::load(
            &crate::map_assets::read(app, &format!("{base}/map.json"))?,
            &crate::map_assets::read(app, &format!("{base}/terrain-heights.bin"))?,
            &crate::map_assets::read(app, &format!("{base}/minimap.jpg"))?,
            layout,
        )
    }

    fn sample(
        app: &AppHandle,
        job: &Job,
        epoch: &AtomicU64,
        map: &ArMap,
        solver: &mut Solver,
    ) -> Sample {
        let started = Instant::now();
        let mut pin_revision = job.pin_revision;
        let result = (|| {
            let window = app.get_webview_window(LABEL)?;
            if !window.is_visible().unwrap_or(false) || !job.is_current(app, epoch) {
                return None;
            }
            let shot = win32::capture_game_top(1600.0)?;
            let (_, _, width, height) = job.context.game.bounds;
            if shot.width != width as usize
                || shot.height != height as usize
                || started.elapsed() > MAX_AGE
                || !job.is_current(app, epoch)
            {
                return None;
            }
            let pose = solver.solve(map, shot.width, shot.height, &shot.bgra)?;
            // Scene updates do not invalidate the camera solve. Project the newest pins
            // available after solving, then verify the revision again before publishing.
            let runtime = app.state::<Runtime>();
            let pins = {
                let state = runtime.0.lock().ok()?;
                if !state.matches_context(
                    &job.context.live,
                    &job.context.slug,
                    job.context.visibility_revision,
                ) {
                    return None;
                }
                pin_revision = state.pin_revision;
                state.scene.pins.clone()
            };
            Some(
                pins.into_iter()
                    .filter_map(|pin| {
                        let (u, v, depth, scale) =
                            map.project(&pose, pin.x, pin.z, shot.width, shot.height)?;
                        Some(ProjectedPin {
                            id: pin.id,
                            kind: pin.kind,
                            label: pin.label,
                            tag: pin.tag,
                            priority: pin.priority,
                            u,
                            v,
                            depth,
                            scale,
                        })
                    })
                    .collect(),
            )
        })();
        Sample {
            started,
            pin_revision,
            pins: result,
        }
    }

    impl Job {
        fn is_current(&self, app: &AppHandle, epoch: &AtomicU64) -> bool {
            current_context(app).as_ref() == Some(&self.context)
                && epoch.load(Ordering::SeqCst) == self.epoch
        }
    }

    fn worker(app: AppHandle, queue: mpsc::Receiver<Work>, epoch: Arc<AtomicU64>) {
        let mut map = None;
        let mut failed: Option<((String, String), Instant)> = None;
        let mut solver = Solver::default();
        while let Ok(work) = queue.recv() {
            let Work::Sample(job) = work else {
                solver.reset();
                continue;
            };
            let key = (job.context.slug.clone(), job.context.live.layout.clone());
            if map.as_ref().is_none_or(|(loaded, _)| loaded != &key)
                && !failed
                    .as_ref()
                    .is_some_and(|(name, at)| name == &key && at.elapsed() < MAP_RETRY)
                && job.is_current(&app, &epoch)
            {
                match load_map(&app, &key.0, &key.1) {
                    Ok(loaded) => {
                        map = Some((key.clone(), loaded));
                        solver.reset();
                        failed = None;
                    }
                    Err(error) => {
                        tracing::warn!(slug = %key.0, layout = %key.1, %error, "无法加载 AR 地图");
                        failed = Some((key.clone(), Instant::now()));
                    }
                }
            }
            let sample = match map.as_ref().filter(|(loaded, _)| loaded == &key) {
                Some((_, map)) => sample(&app, &job, &epoch, map, &mut solver),
                _ => Sample {
                    started: Instant::now(),
                    pin_revision: job.pin_revision,
                    pins: None,
                },
            };
            if sample.pins.is_none()
                || sample.started.elapsed() > MAX_AGE
                || !job.is_current(&app, &epoch)
            {
                solver.reset();
            }
            let _ = job.done.send(sample);
        }
    }

    struct Pump {
        queue: mpsc::Sender<Work>,
        context: Option<Context>,
        epoch: Arc<AtomicU64>,
        pending: Option<(u64, oneshot::Receiver<Sample>)>,
        sample: Option<Sample>,
        last_frame: Option<Frame>,
    }

    impl Pump {
        fn new(queue: mpsc::Sender<Work>, epoch: Arc<AtomicU64>) -> Self {
            Self {
                queue,
                context: None,
                epoch,
                pending: None,
                sample: None,
                last_frame: None,
            }
        }

        fn leave_visible(&mut self) -> bool {
            if self.context.take().is_none() {
                return false;
            }
            self.epoch.fetch_add(1, Ordering::SeqCst);
            let _ = self.queue.send(Work::Reset);
            self.sample = None;
            self.last_frame = None;
            true
        }

        fn hide(&mut self, app: &AppHandle) -> bool {
            if self.leave_visible() {
                overlay::set_ar_bounds(app, None);
                let app_state = app.state::<AppState>();
                let snapshot = app_state.engine.snapshot();
                let runtime = app.state::<Runtime>();
                if let Ok(state) = runtime.0.lock() {
                    let frame = Frame {
                        locked: false,
                        phase: state.scene.phase,
                        opacity: opacity(&snapshot.ui),
                        overlay_open: app_state.status().overlay_visible,
                        pins: Vec::new(),
                    };
                    let _ = app.emit_to(EventTarget::webview_window(LABEL), EVENT, &frame);
                }
            }
            false
        }

        fn tick(&mut self, app: &AppHandle, candidate: bool) -> bool {
            if !candidate {
                return self.hide(app);
            }
            let Some(current) = current_context(app) else {
                return self.hide(app);
            };
            if self.context.as_ref().is_some_and(|shown| shown != &current) {
                // Match, window geometry or visible session changed. Clear before reopening.
                return self.hide(app);
            }
            if !overlay::set_ar_bounds(app, Some(current.game.bounds)) {
                return self.hide(app);
            }
            self.context = Some(current.clone());

            let app_state = app.state::<AppState>();
            let snapshot = app_state.engine.snapshot();
            let runtime = app.state::<Runtime>();
            let Some(state) = runtime.0.lock().ok() else {
                return self.hide(app);
            };
            if !opted_in(&snapshot.ui)
                || !state.matches_context(&current.live, &current.slug, current.visibility_revision)
                || match_context(&snapshot).as_ref() != Some(&current.live)
            {
                drop(state);
                return self.hide(app);
            }

            let epoch = self.epoch.load(Ordering::SeqCst);
            let mut received = false;
            if let Some((pending_epoch, rx)) = &mut self.pending {
                match rx.try_recv() {
                    Ok(sample) => {
                        if *pending_epoch == epoch
                            && sample.pin_revision == state.pin_revision
                            && Instant::now().duration_since(sample.started) <= MAX_AGE
                        {
                            self.sample = Some(sample);
                            received = true;
                        }
                        self.pending = None;
                    }
                    Err(oneshot::error::TryRecvError::Closed) => self.pending = None,
                    Err(oneshot::error::TryRecvError::Empty) => {}
                }
            }

            if self.pending.is_none() && !state.scene.pins.is_empty() {
                let (done, rx) = oneshot::channel();
                if self
                    .queue
                    .send(Work::Sample(Job {
                        epoch,
                        context: current,
                        pin_revision: state.pin_revision,
                        done,
                    }))
                    .is_ok()
                {
                    self.pending = Some((epoch, rx));
                }
            }

            let pins = self
                .sample
                .as_ref()
                .and_then(|sample| sample.frame_pins(state.pin_revision, Instant::now()));
            let frame = Frame {
                // An empty locked frame replaces old ownership pins without the
                // webview's fade for a temporary loss of camera lock.
                locked: pins.is_some(),
                phase: state.scene.phase,
                opacity: opacity(&snapshot.ui),
                overlay_open: app_state.status().overlay_visible,
                pins: pins.unwrap_or_default().to_vec(),
            };
            if (received && frame.locked) || self.last_frame.as_ref() != Some(&frame) {
                let _ = app.emit_to(EventTarget::webview_window(LABEL), EVENT, &frame);
            }
            self.last_frame = Some(frame);
            true
        }
    }

    pub(super) fn start(app: &AppHandle) {
        let (queue, rx) = mpsc::channel();
        let handle = app.clone();
        let epoch = Arc::new(AtomicU64::new(0));
        let worker_epoch = Arc::clone(&epoch);
        if let Err(error) = std::thread::Builder::new()
            .name("bax-ar-capture".into())
            .spawn(move || worker(handle, rx, worker_epoch))
        {
            tracing::warn!(%error, "无法启动 AR 捕获线程");
            return;
        }
        let pump = Arc::new(Mutex::new(Pump::new(queue, epoch)));
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let mut visible = false;
            loop {
                let started = Instant::now();
                let candidate = current_context(&app).is_some();
                if !candidate && !visible {
                    tokio::time::sleep(IDLE).await;
                    continue;
                }
                let (done, completed) = oneshot::channel();
                let handle = app.clone();
                let pump = Arc::clone(&pump);
                if app
                    .run_on_main_thread(move || {
                        let _ = done.send(
                            pump.lock()
                                .is_ok_and(|mut pump| pump.tick(&handle, candidate)),
                        );
                    })
                    .is_err()
                {
                    break;
                }
                let Ok(shown) = completed.await else { break };
                visible = shown;
                let interval = if candidate || visible { ACTIVE } else { IDLE };
                tokio::time::sleep(interval.saturating_sub(started.elapsed())).await;
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn initially_hidden_is_idle_and_each_visible_exit_resets_once() {
            let (queue, work) = mpsc::channel();
            let epoch = Arc::new(AtomicU64::new(0));
            let mut pump = Pump::new(queue, epoch.clone());
            assert!(!pump.leave_visible());
            assert!(work.try_recv().is_err());
            assert_eq!(epoch.load(Ordering::SeqCst), 0);

            pump.context = Some(Context {
                visibility_revision: 1,
                live: MatchContext {
                    id: MatchId(1),
                    map: "coast".into(),
                    layout: "matchmaking".into(),
                    replay: false,
                    log_file: None,
                },
                game: GameWindow {
                    hwnd: 1,
                    bounds: (0, 0, 1920, 1080),
                },
                slug: "coast".into(),
            });
            assert!(pump.leave_visible());
            assert!(matches!(work.try_recv(), Ok(Work::Reset)));
            assert!(!pump.leave_visible());
            assert!(work.try_recv().is_err());
            assert_eq!(epoch.load(Ordering::SeqCst), 1);
        }

        #[test]
        fn older_projected_pins_are_hidden_until_a_current_sample_arrives() {
            let started = Instant::now();
            let mut sample = Sample {
                started,
                pin_revision: 5,
                pins: Some(vec![ProjectedPin {
                    id: "a".into(),
                    kind: "own_recon".into(),
                    label: "A".into(),
                    tag: None,
                    priority: 0.1,
                    u: 0.5,
                    v: 0.5,
                    depth: 10.0,
                    scale: 1.0,
                }]),
            };
            assert_eq!(
                sample.frame_pins(5, started).map(|pins| pins.len()),
                Some(1)
            );
            assert_eq!(
                sample.frame_pins(6, started).map(|pins| pins.len()),
                Some(0)
            );
            sample.pin_revision = 6;
            assert_eq!(
                sample.frame_pins(6, started).map(|pins| pins.len()),
                Some(1)
            );
            assert!(
                sample
                    .frame_pins(6, started + MAX_AGE + Duration::from_millis(1))
                    .is_none()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn old_settings_default_and_opacity_is_clamped() {
        let mut ui = BTreeMap::new();
        assert!(!opted_in(&ui));
        assert_eq!(opacity(&ui), 0.82);
        ui.insert(OPT_IN_KEY.into(), json!({ "arGroundOverlay": "true" }));
        assert!(!opted_in(&ui));
        ui.insert(OPT_IN_KEY.into(), json!({ "arGroundOverlay": true }));
        assert!(opted_in(&ui));
        for (value, expected) in [(json!(0), 0.4), (json!(4), 1.0), (json!("0.7"), 0.82)] {
            ui.insert(APPEARANCE_KEY.into(), json!({ "arOpacity": value }));
            assert_eq!(opacity(&ui), expected);
        }
    }

    #[test]
    fn disabling_clears_open_intent_and_invalidates_in_flight_frames() {
        let mut state = State::default();
        state.toggle(false);
        assert!(!state.open);
        state.toggle(true);
        let in_flight = state.visibility_revision;
        state.set_open(false);
        assert!(!state.open);
        state.toggle(true);
        assert!(state.open);
        assert_ne!(in_flight, state.visibility_revision);
    }

    #[test]
    fn validates_slugs_and_scene_phase() {
        for slug in [
            "../coast",
            "coast/river",
            "coast\\river",
            "coast%2f",
            "COAST",
            "coast-",
            "",
        ] {
            assert!(!valid_slug(slug));
        }
        assert!(valid_slug("kadaga-military-base"));
        assert_eq!(map_key("Central Village_network-ranked"), "centralvillage");
        assert!(
            Scene {
                phase: 4,
                ..Scene::default()
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn scene_updates_keep_the_visible_context_until_the_match_changes() {
        let mut state = State::default();
        let mut scene = Scene {
            slug: Some("coast".into()),
            phase: 2,
            pins: vec![ScenePin {
                id: "a".into(),
                kind: "own_recon".into(),
                label: "A".into(),
                tag: None,
                priority: 0.5,
                x: 10.0,
                z: -20.0,
            }],
        };
        assert!(scene.validate().is_ok());
        let live = MatchContext {
            id: MatchId(1),
            map: "coast".into(),
            layout: "matchmaking".into(),
            replay: false,
            log_file: None,
        };
        state.set_open(true);
        let visible = state.visibility_revision;
        state.set_scene(scene.clone(), Some(live.clone()));
        let original = state.pin_revision;
        state.set_scene(scene.clone(), Some(live.clone()));
        assert_eq!(state.pin_revision, original);
        scene.phase = 3;
        state.set_scene(scene.clone(), Some(live.clone()));
        assert_eq!(state.pin_revision, original);
        scene.pins[0].priority = 0.9;
        state.set_scene(scene.clone(), Some(live.clone()));
        assert_ne!(state.pin_revision, original);
        assert!(state.matches_context(&live, "coast", visible));
        let changed_pin = state.pin_revision;
        let next = MatchContext {
            id: MatchId(2),
            ..live.clone()
        };
        state.set_scene(scene.clone(), Some(next.clone()));
        assert_eq!(state.pin_revision, changed_pin);
        assert!(!state.matches_context(&live, "coast", visible));
        assert!(state.matches_context(&next, "coast", visible));
        state.set_scene(
            scene.clone(),
            Some(MatchContext {
                id: MatchId(2),
                replay: true,
                ..live
            }),
        );
        assert!(!state.matches_context(&next, "coast", visible));
        scene.pins.push(scene.pins[0].clone());
        assert!(scene.validate().is_err());
    }

    #[test]
    fn frame_uses_numeric_phase_and_independent_hud_visibility() -> serde_json::Result<()> {
        let frame = Frame {
            locked: true,
            phase: 3,
            opacity: 0.82,
            overlay_open: false,
            pins: Vec::new(),
        };
        let payload = serde_json::to_value(frame)?;
        assert_eq!(payload["phase"], 3);
        assert_eq!(payload["overlayOpen"], false);
        assert_eq!(payload["locked"], true);
        Ok(())
    }
}
