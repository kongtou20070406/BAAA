//! 空军计时：己方卡组战机与敌方固定翼空军的全自动冷却追踪，零手动输入。

pub mod deck;
pub mod enemy;
pub mod model;
pub mod screen;
pub mod tracker;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bax_core::{MatchId, PlayerId, Team};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::battle::model::Reading;
use enemy::{CorpusPrior, EnemyIntel, EnemyStatus, EnemyTracker};
use tracker::Tracker;

pub const AIR_EVENT: &str = "bax://air";
const POLL: Duration = Duration::from_secs(1);
const GLYPH_CACHE_FILE: &str = "air-glyphs.json";
const ENEMY_REPORT_DEPTH: u32 = 15;
const CORPUS_REPORT_LIMIT: u32 = 120;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AirStatus {
    pub game_version: String,
    pub deck: Option<String>,
    pub own: Vec<tracker::Card>,
    pub airborne_units: Vec<tracker::AirborneUnit>,
    pub names_known: bool,
    pub enemy: EnemyStatus,
}

#[derive(Debug, Default)]
struct Inner {
    tracker: Tracker,
    enemy: EnemyTracker,
    deck: Option<String>,
    names: screen::NameBook,
    glyph_cache: BTreeMap<i64, Vec<screen::Glyphs>>,
    glyph_cache_path: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub struct AirState(Mutex<Inner>);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn load_glyph_cache(path: &Path) -> BTreeMap<i64, Vec<screen::Glyphs>> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_glyph_cache(path: &Path, cache: &BTreeMap<i64, Vec<screen::Glyphs>>) {
    if let Ok(json) = serde_json::to_vec(cache) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

impl AirState {
    pub fn status(&self) -> AirStatus {
        let Ok(inner) = self.0.lock() else {
            return AirStatus::default();
        };
        AirStatus {
            game_version: model::game_version().to_owned(),
            deck: inner.deck.clone(),
            own: inner.tracker.view(),
            airborne_units: inner.tracker.airborne_units(),
            names_known: !inner.names.is_empty(),
            enemy: inner.enemy.status(),
        }
    }

    fn with<T>(&self, change: impl FnOnce(&mut Inner) -> T) -> Option<T> {
        self.0.lock().ok().map(|mut inner| change(&mut inner))
    }
}

fn publish(app: &AppHandle) {
    if let Some(state) = app.try_state::<AirState>() {
        let _ = app.emit(AIR_EVENT, &state.status());
    }
}

/// 删除一条被用户判定为误报的敌方空军计时，并把该造价在本局降权。
pub fn dismiss_enemy_timer(app: &AppHandle, key: &str) {
    let Some(state) = app.try_state::<AirState>() else {
        return;
    };
    if state.with(|inner| inner.enemy.dismiss_timer(key)) == Some(true) {
        tracing::info!("已删除误报的敌方空军计时并降低该造价权重");
        publish(app);
    }
}

pub fn observe(app: &AppHandle, previous: &Reading, next: &Reading) {
    let phase = |remaining: u32| remaining.saturating_sub(1) / crate::battle::model::PHASE_SECS;
    if phase(previous.remaining) != phase(next.remaining) {
        return;
    }
    let losses = next.enemy.destroyed - previous.enemy.destroyed;
    let kills = next.own.destroyed - previous.own.destroyed;
    if losses <= 0 && kills <= 0 {
        return;
    }
    let Some(state) = app.try_state::<AirState>() else {
        return;
    };
    let now = now_ms();
    let result = state.with(|inner| {
        let own_changed = losses > 0 && inner.tracker.own_destroyed(losses, now);
        let enemy_event = (kills > 0)
            .then(|| inner.enemy.observe_kill_jump(kills, now))
            .flatten();
        (own_changed, enemy_event)
    });
    let Some((own_changed, enemy_event)) = result else {
        return;
    };
    if own_changed {
        tracing::info!(value = losses, "刚离场的己方战机改记为被击落");
    }
    if let Some(ev) = &enemy_event {
        tracing::info!(
            unit_id = ev.unit_id,
            cost = ev.cost,
            jump = ev.jump,
            destroyed_secs = ev.destroyed_secs,
            confidence = ?ev.confidence,
            visual_hit = ev.visual_hit,
            mixed_death = ev.mixed_death,
            "多信号融合捕捉到敌方固定翼击落，已自动计时"
        );
    }
    if own_changed || enemy_event.is_some() {
        publish(app);
    }
}

pub fn observe_frame(app: &AppHandle, frame: &screen::Frame<'_>) {
    let Some(state) = app.try_state::<AirState>() else {
        return;
    };
    let tab = screen::fighter_tab(frame);
    let planes = screen::airborne(frame);
    // L2 严控门禁：未显式开启 L2 敌方标记扫描开关时，绝不执行敌机红标像素扫描。
    let enemy_scan = if crate::overlay::l2_enemy_scan_enabled(app) {
        screen::enemy_air_markers(frame)
    } else {
        screen::EnemyAirScan::default()
    };
    let now = now_ms();
    let mut cache_to_save: Option<(PathBuf, BTreeMap<i64, Vec<screen::Glyphs>>)> = None;

    let outcome = state.with(|inner| {
        let enemy_scan_changed = inner.enemy.observe_scan(enemy_scan, now);

        let cards = inner.tracker.cards();
        if cards == 0 {
            return Some((false, false, Vec::new(), false, enemy_scan_changed));
        }
        let mut learned = false;
        let mut calibrated = false;
        if let Some(tab) = tab {
            let names: Vec<Option<screen::Glyphs>> = tab.iter().map(|c| c.name.clone()).collect();
            let first = inner.names.is_empty();
            let newly_learned = inner.names.learn(names, cards);
            learned = newly_learned && first;
            if newly_learned {
                let unit_ids = inner.tracker.unit_ids();
                if inner.names.export_to(&unit_ids, &mut inner.glyph_cache)
                    && let Some(path) = &inner.glyph_cache_path
                {
                    cache_to_save = Some((path.clone(), inner.glyph_cache.clone()));
                }
            }
            calibrated = inner.tracker.calibrate_from_tab(&tab, now);
        }
        if inner.names.is_empty() {
            return Some((learned, calibrated, Vec::new(), false, enemy_scan_changed));
        }
        let seen: Vec<tracker::Sighted> = planes
            .iter()
            .map(|plane| tracker::Sighted {
                card: inner.names.identify(&plane.name),
                hp: plane.hp,
                fuel: plane.fuel,
                returning: plane.returning,
            })
            .collect();
        let before_units = inner.tracker.airborne_units();
        let left = inner.tracker.observe_air(&seen, now);
        let after_units = inner.tracker.airborne_units();
        Some((
            learned,
            calibrated,
            left,
            before_units != after_units,
            enemy_scan_changed,
        ))
    });

    if let Some((path, cache)) = cache_to_save {
        save_glyph_cache(&path, &cache);
    }

    let Some(Some((learned, calibrated, left, airborne_changed, enemy_scan_changed))) = outcome
    else {
        return;
    };
    if learned {
        tracing::info!("从战机页签学到机名字形并已缓存");
    }
    if calibrated {
        tracing::debug!("已根据战机页签饼图/可用状态校准己方冷却");
    }
    for departure in &left {
        tracing::info!(
            card = departure.card,
            reason = ?departure.reason,
            lost_hp = departure.lost_hp,
            airborne_secs = departure.airborne_ms / 1000,
            was_returning = departure.was_returning,
            "己方战机离场，已自动计时"
        );
    }
    if learned || calibrated || airborne_changed || !left.is_empty() || enemy_scan_changed {
        publish(app);
    }
}

pub fn own_planes(cards: &[deck::Card]) -> Vec<(model::Loadout, u32)> {
    cards
        .iter()
        .filter_map(|card| Some((model::loadout(card.unit_id, &card.option_ids)?, card.count)))
        .collect()
}

struct MatchContext {
    key: String,
    match_id: MatchId,
    deck: Option<String>,
    enemies: Vec<PlayerId>,
    enemy_country_hint: Option<String>,
}

fn spec_country(spec_id: u32) -> Option<&'static str> {
    match spec_id {
        7 | 8 | 9 | 10 | 12 | 15 => Some("Russia"),
        3 | 4 | 5 | 6 | 13 | 16 => Some("USA"),
        _ => None,
    }
}

fn current_match(app: &AppHandle) -> Option<MatchContext> {
    let state = app.try_state::<crate::app::AppState>()?;
    let snapshot = state.engine.snapshot();
    let current = snapshot.current.as_ref()?;
    let mut enemies = Vec::new();
    let mut us_votes = 0u32;
    let mut ru_votes = 0u32;
    if let Some(self_team @ (Team::Alpha | Team::Bravo)) = current.self_team {
        for p in &current.players {
            if matches!(p.team, Some(Team::Alpha | Team::Bravo))
                && p.team != Some(self_team)
                && !p.is_self
            {
                enemies.push(p.id);
                if let Some(profile) = &p.profile {
                    let specs = if !profile.last_specs.is_empty() {
                        &profile.last_specs
                    } else {
                        &profile.favorite_specs
                    };
                    for sp in specs.iter().take(2) {
                        if let Some(&id) = sp.ids.first() {
                            match spec_country(id) {
                                Some("USA") => us_votes += 1,
                                Some("Russia") => ru_votes += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }
    enemies.sort_by_key(|p| p.get());
    let enemy_country_hint = if us_votes > ru_votes && us_votes >= 2 {
        Some("USA".to_owned())
    } else if ru_votes > us_votes && ru_votes >= 2 {
        Some("Russia".to_owned())
    } else {
        None
    };
    Some(MatchContext {
        key: format!(
            "{}:{}",
            current.match_id.0,
            current.discovered_at.as_millis()
        ),
        match_id: current.match_id,
        deck: current.deck.clone(),
        enemies,
        enemy_country_hint,
    })
}

fn data_dir_of(app: &AppHandle) -> Option<PathBuf> {
    app.try_state::<crate::app::AppState>()
        .map(|s| s.status().data_dir)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(bax_engine::default_data_dir)
}

fn load_corpus(store: &bax_store::Store) -> CorpusPrior {
    let Ok(rows) = store.match_history(CORPUS_REPORT_LIMIT, 0) else {
        return CorpusPrior::default();
    };
    let mut raws = Vec::new();
    for row in rows {
        if let Ok(Some(stored)) = store.report(row.match_id) {
            raws.push(stored.raw);
        }
    }
    CorpusPrior::from_raw_reports(raws.iter().map(String::as_str))
}

fn build_enemy_intel(
    store: &bax_store::Store,
    current_match_id: MatchId,
    enemies: &[PlayerId],
    country_hint: Option<String>,
) -> EnemyIntel {
    let mut player_reports = Vec::with_capacity(enemies.len());
    for &pid in enemies {
        let raws: Vec<String> = store
            .recent_player_reports(pid, ENEMY_REPORT_DEPTH)
            .unwrap_or_default()
            .into_iter()
            .filter(|(mid, _)| *mid != current_match_id)
            .map(|(_, raw)| raw)
            .collect();
        if !raws.is_empty() {
            player_reports.push((pid.get(), raws));
        }
    }
    EnemyIntel::build(&player_reports, country_hint)
}

fn restore_glyph_cache(state: &AirState, data_dir: &Path) {
    let cache_path = data_dir.join(GLYPH_CACHE_FILE);
    let cache = load_glyph_cache(&cache_path);
    let cached_units = cache.len();
    state.with(|inner| {
        inner.glyph_cache = cache;
        inner.glyph_cache_path = Some(cache_path);
    });
    if cached_units > 0 {
        tracing::info!(cached_units, "已加载持久化机名字形缓存");
    }
}

pub fn start(app: AppHandle) {
    let spawned = std::thread::Builder::new()
        .name("bax-air".into())
        .spawn(move || {
            let data_dir = data_dir_of(&app);
            let db_path = data_dir.as_ref().map(|d| d.join("bax.db"));
            let mut store = None;
            let mut active = false;
            let mut deck_seen: Option<(Option<String>, Option<SystemTime>)> = None;
            let mut intel_seen: Option<(String, Vec<PlayerId>, u32, Option<String>)> = None;
            let mut ready_checked = now_ms();

            loop {
                std::thread::sleep(POLL);
                let Some(state) = app.try_state::<AirState>() else {
                    continue;
                };
                if !crate::overlay::air_prediction_enabled(&app) {
                    if active {
                        state.with(|inner| *inner = Inner::default());
                        publish(&app);
                        store = None;
                        deck_seen = None;
                        intel_seen = None;
                        active = false;
                    }
                    continue;
                }
                if !active {
                    if let Some(dir) = &data_dir {
                        restore_glyph_cache(&state, dir);
                    }
                    ready_checked = now_ms();
                    active = true;
                }
                if store.is_none()
                    && let Some(path) = db_path.as_deref()
                {
                    store = bax_store::Store::open(path).ok();
                    if let Some(st) = store.as_ref() {
                        let corpus = load_corpus(st);
                        if !corpus.is_empty() {
                            tracing::info!("已构建本地 1.3.x 空军造价先验语料");
                        }
                        state.with(|inner| inner.enemy.set_corpus(corpus));
                    }
                }

                let current = current_match(&app);
                let mut dirty = false;

                if let Some(ctx) = &current {
                    let match_changed = state.with(|inner| {
                        let a = inner.tracker.begin_match(&ctx.key);
                        let b = inner.enemy.begin_match(&ctx.key);
                        a || b
                    }) == Some(true);
                    if match_changed {
                        intel_seen = None;
                        dirty = true;
                    }
                }

                let name = current.as_ref().and_then(|c| c.deck.clone());
                let dir = deck::decks_dir();
                let modified = name.as_deref().zip(dir.as_deref()).and_then(|(name, dir)| {
                    std::fs::metadata(dir.join(format!("{name}.dek")))
                        .ok()?
                        .modified()
                        .ok()
                });
                let key = (name.clone(), modified);
                if deck_seen.as_ref() != Some(&key) {
                    let own = name
                        .as_deref()
                        .zip(dir.as_deref())
                        .and_then(|(name, dir)| deck::read_aircraft(dir, name))
                        .map(|cards| own_planes(&cards))
                        .unwrap_or_default();
                    let preloaded = state
                        .with(|inner| {
                            inner.deck = name.clone();
                            inner.tracker.set_own(own.clone());
                            let unit_ids = inner.tracker.unit_ids();
                            inner.names.preload(&unit_ids, &inner.glyph_cache)
                        })
                        .unwrap_or(0);
                    if name.is_some() {
                        tracing::info!(
                            planes = own.len(),
                            preloaded,
                            "读取卡组里的战机并预热字形缓存"
                        );
                    }
                    deck_seen = Some(key);
                    dirty = true;
                }

                if let (Some(ctx), Some(st)) = (&current, store.as_ref())
                    && !ctx.enemies.is_empty()
                {
                    let total_reports = st.report_count().unwrap_or(0);
                    let sig = (
                        ctx.key.clone(),
                        ctx.enemies.clone(),
                        total_reports,
                        ctx.enemy_country_hint.clone(),
                    );
                    if intel_seen.as_ref() != Some(&sig) {
                        let intel = build_enemy_intel(
                            st,
                            ctx.match_id,
                            &ctx.enemies,
                            ctx.enemy_country_hint.clone(),
                        );
                        let reports = intel.report_count;
                        let threats = intel.threats.len();
                        let nuke_suspects = intel.nuke_suspects.len();
                        let country = intel.country.clone();
                        state.with(|inner| inner.enemy.set_intel(intel));
                        tracing::info!(
                            reports,
                            threats,
                            nuke_suspects,
                            country = country.as_deref().unwrap_or("-"),
                            "已更新敌方固定翼挂载画像"
                        );
                        intel_seen = Some(sig);
                        dirty = true;
                    }
                }

                let now = now_ms();
                // 己方战机冷却到点：响一声。只在到点的那一秒报一次。
                let ready = state
                    .with(|inner| inner.tracker.ready_between(ready_checked, now).len())
                    .unwrap_or(0);
                ready_checked = now;
                if ready > 0 {
                    tracing::info!(planes = ready, "己方战机冷却结束");
                    crate::overlay::on_air_ready(&app);
                }
                dirty |= state.with(|inner| {
                    let a = inner.tracker.prune(now);
                    let b = inner.enemy.prune(now);
                    a || b
                }) == Some(true);
                if dirty {
                    publish(&app);
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "无法启动空军线程");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deck_cards_become_planes_with_their_own_delays() {
        let cards = [
            deck::Card {
                unit_id: 169,
                option_ids: vec![],
                count: 2,
            },
            deck::Card {
                unit_id: 999_999,
                option_ids: vec![],
                count: 1,
            },
        ];
        let own = own_planes(&cards);
        assert_eq!(own.len(), 1);
        assert_eq!((own[0].0.name.as_str(), own[0].1), ("Su-35S", 2));
    }

    #[test]
    fn the_window_gets_cards_with_their_timers() {
        let state = AirState::default();
        state.with(|inner| {
            inner.tracker.set_own(own_planes(&[deck::Card {
                unit_id: 169,
                option_ids: vec![],
                count: 2,
            }]));
        });
        let json = serde_json::to_value(state.status()).expect("序列化");
        assert_eq!(json["namesKnown"], false);
        assert_eq!(json["own"][0]["name"], "Su-35S");
        assert_eq!(json["own"][0]["copies"], 2);
        assert_eq!(json["own"][0]["airborne"], 0);
        assert!(json["own"][0]["outOfAmmo"].as_i64().is_some());
        assert_eq!(json["own"][0]["timers"], serde_json::json!([]));
        assert_eq!(json["enemy"]["timers"], serde_json::json!([]));
    }
}
