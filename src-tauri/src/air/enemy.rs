//! 敌方固定翼空军的多信号自动融合追踪。
//!
//! 不读内存、不抓包，融合四路独立信息自动捕捉敌机击落并套用精确 1.3.0 挂载冷却公式：
//! 1. **战前/局内多场战报先验**：读取 `bax.db` 中敌方 5 名玩家最近多场 1.3.x 战报里的精确
//!    `OptionIds` 与造价，结合阵营约束构建本局敌方空军挂载画像（高威胁核机/战略轰炸/隐身机优先标出）；
//! 2. **本地 1.3.x 语料先验**：统计本机已归档 1.3.x 战报里各造价属于固定翼 vs 非固定翼的先验概率，
//!    自动过滤与地面载具同价位的误报；
//! 3. **画面视觉信号**：`screen::enemy_air_markers` 实时扫描 3D 战场空域中的敌方空中盾牌标记与受损状态，
//!    大幅提升对应时间窗内的飞机先验概率，并支持同 0.5 秒内“飞机+地面同死”的组合拆解；
//! 4. **顶部计分 HUD 击杀跳变**：己方击杀值（`own.destroyed`）跳变时做贝叶斯融合与精确挂载公式计时。

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use super::model::{self, Loadout};
use super::screen::EnemyAirScan;
use super::tracker::READY_LINGER_MS;

/// 敌方疑似携带核弹的玩家情报（核弹 CD 46 分钟，一局只可能用一次，不计 CD，仅开局预警）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnemyNukeSuspect {
    pub player_id: u64,
    pub planes: Vec<String>,
    pub seen_games: u32,
    pub total_games: u32,
}

/// 敌方战报池里的高威胁/常见非核机型摘要，用于情报提示。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnemyThreat {
    pub unit_id: i64,
    pub name: String,
    pub cost: i64,
    pub destroyed: i64,
    pub out_of_ammo: i64,
    pub options: Vec<String>,
    pub seen_games: u32,
    pub players: u32,
    pub nuke: bool,
}

/// 一名敌方玩家近期战报里常带的一种固定翼（不含核挂载）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnemyPlayerPlane {
    pub unit_id: i64,
    pub name: String,
    pub seen_games: u32,
}

/// 一名敌方玩家的空军习惯：挂在开局名单里这名玩家的那一行。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnemyPlayerAir {
    pub player_id: u64,
    /// 读到的这名玩家的 1.3.x 战报场数。
    pub games: u32,
    /// 出现场次最多的几种，最常见的在前。
    pub planes: Vec<EnemyPlayerPlane>,
}

/// 名单里每名玩家最多列出的机型数。
const PLANES_PER_PLAYER: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    /// 视觉+先验双命中，或高价位/高概率唯一锁定。
    Confirmed,
    /// 敌方历史挂载高度吻合，但未拍到空中盾牌或存在同价竞争。
    Likely,
}

/// 一条自动捕捉到的敌方固定翼击落冷却计时。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnemyTimer {
    pub key: String,
    pub unit_id: i64,
    pub name: String,
    pub cost: i64,
    pub options: Vec<String>,
    pub started_at: u64,
    pub ready_at: u64,
    /// 同价位存在多个候选挂载时的冷却区间下限与上限（Unix 毫秒）；无歧义时与 `ready_at` 相同。
    pub ready_at_min: u64,
    pub ready_at_max: u64,
    pub confidence: Confidence,
    pub visual_hit: bool,
}

/// 传给前端的敌方空军状态摘要。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnemyStatus {
    pub country: Option<String>,
    pub intel_reports: u32,
    pub spotted: u32,
    pub nuke_suspects: Vec<EnemyNukeSuspect>,
    pub threats: Vec<EnemyThreat>,
    pub players: Vec<EnemyPlayerAir>,
    pub timers: Vec<EnemyTimer>,
}

/// 一次成功匹配的敌机击落事件（写诊断日志用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnemyKillEvent {
    pub unit_id: i64,
    pub cost: i64,
    pub jump: i32,
    pub destroyed_secs: i64,
    pub confidence: Confidence,
    pub visual_hit: bool,
    pub mixed_death: bool,
}

#[derive(Debug, Clone)]
struct LoadoutEntry {
    loadout: Loadout,
    weight: f64,
    seen_games: u32,
    players: HashSet<u64>,
}

/// 一种挂载：国家、造价、单位编号、排过序的挂载编号。
type PlaneKey = (String, i64, i64, Vec<i64>);

/// 从本地 `bax.db` 1.3.x 战报里提炼的全局造价先验：区分某造价属于固定翼还是地面/直升机。
#[derive(Debug, Default, Clone)]
pub struct CorpusPrior {
    /// `(country, cost)` -> 固定翼挂载权重。
    planes: HashMap<(String, i64), Vec<(Loadout, f64)>>,
    /// `cost` -> 非固定翼单位阵亡权重。
    non_plane_cost: HashMap<i64, f64>,
}

impl CorpusPrior {
    /// 从若干份原始战报 JSON 里统计 1.3.x 造价先验。只采纳飞机造价与 1.3.0 目录完全吻合的战报。
    pub fn from_raw_reports<'a>(reports: impl IntoIterator<Item = &'a str>) -> Self {
        let mut plane_counts: HashMap<PlaneKey, (Loadout, u32)> = HashMap::new();
        let mut non_plane_cost: HashMap<i64, f64> = HashMap::new();
        for raw in reports {
            let Ok(root) = serde_json::from_str::<serde_json::Value>(raw) else {
                continue;
            };
            let Some(data) = root
                .get("matchInfo")
                .and_then(|m| m.get("Data"))
                .and_then(|d| d.as_object())
            else {
                continue;
            };
            if !is_130_compatible(data) {
                continue;
            }
            for player in data.values() {
                let Some(units) = player.get("UnitData").and_then(|u| u.as_object()) else {
                    continue;
                };
                for u in units.values() {
                    let Some(uid) = u.get("Id").and_then(|v| v.as_i64()) else {
                        continue;
                    };
                    let Some(cost) = u.get("Cost").and_then(|v| v.as_i64()) else {
                        continue;
                    };
                    let dead = u.get("DeathTime").and_then(|v| v.as_i64()).unwrap_or(0) > 0;
                    if !dead {
                        continue;
                    }
                    let mut opts = option_ids(u);
                    if let Some(loadout) = model::loadout(uid, &opts) {
                        if loadout.cost == cost && !loadout.nuke {
                            opts.sort_unstable();
                            let key = (loadout.country.clone(), cost, uid, opts);
                            plane_counts
                                .entry(key)
                                .and_modify(|e| e.1 += 1)
                                .or_insert((loadout, 1));
                        }
                    } else {
                        *non_plane_cost.entry(cost).or_default() += 1.0;
                    }
                }
            }
        }
        let mut planes: HashMap<(String, i64), Vec<(Loadout, f64)>> = HashMap::new();
        for ((country, cost, _, _), (loadout, count)) in plane_counts {
            planes
                .entry((country, cost))
                .or_default()
                .push((loadout, f64::from(count)));
        }
        for list in planes.values_mut() {
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
        }
        Self {
            planes,
            non_plane_cost,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.planes.is_empty() && self.non_plane_cost.is_empty()
    }
}

/// 敌方 5 名玩家的历史挂载画像（由 `bax.db` 近期多场战报构建）。
#[derive(Debug, Default, Clone)]
pub struct EnemyIntel {
    pub country: Option<String>,
    pub report_count: u32,
    planes_by_cost: HashMap<i64, Vec<LoadoutEntry>>,
    non_plane_cost: HashMap<i64, f64>,
    nuke_costs: HashSet<i64>,
    pub nuke_suspects: Vec<EnemyNukeSuspect>,
    pub threats: Vec<EnemyThreat>,
    pub players: Vec<EnemyPlayerAir>,
}

/// 一名玩家带过的一种固定翼：机名、国家、出现的场数、按新旧加权的场数。
#[derive(Debug)]
struct PlaneHabit {
    name: String,
    country: String,
    seen_games: u32,
    weight: f64,
}

#[derive(Debug, Default)]
struct NukeAcc {
    weight: f64,
    seen_games: u32,
    planes: BTreeMap<String, f64>,
    costs: HashSet<i64>,
}

impl EnemyIntel {
    /// 根据各敌方玩家最近多场原始战报构建挂载池。`player_reports` 按时间从新到旧排列。
    pub fn build(player_reports: &[(u64, Vec<String>)], country_hint: Option<String>) -> Self {
        let mut plane_map: HashMap<(i64, Vec<i64>), LoadoutEntry> = HashMap::new();
        let mut non_plane_cost: HashMap<i64, f64> = HashMap::new();
        let mut country_votes: BTreeMap<String, f64> = BTreeMap::new();
        let mut nuke_acc: HashMap<(u64, String), NukeAcc> = HashMap::new();
        let mut player_games: HashMap<u64, u32> = HashMap::new();
        let mut habits: BTreeMap<u64, (u32, HashMap<i64, PlaneHabit>)> = BTreeMap::new();
        let mut report_count = 0u32;

        for (player_id, raws) in player_reports {
            let pid_str = player_id.to_string();
            for (age_idx, raw) in raws.iter().enumerate() {
                let Ok(root) = serde_json::from_str::<serde_json::Value>(raw) else {
                    continue;
                };
                let Some(data) = root
                    .get("matchInfo")
                    .and_then(|m| m.get("Data"))
                    .and_then(|d| d.as_object())
                else {
                    continue;
                };
                let Some(units) = data
                    .get(&pid_str)
                    .and_then(|p| p.get("UnitData"))
                    .and_then(|u| u.as_object())
                else {
                    continue;
                };
                *player_games.entry(*player_id).or_default() += 1;
                let recency = 1.0 / (1.0 + 0.30 * age_idx as f64);

                // 核弹预警扫描：不依赖 Cost 字段（存活返航的核机 WasRefunded=true 会省略 Cost），也不限 1.3.0 造价变动。
                let mut seen_nuke_countries: HashSet<String> = HashSet::new();
                for u in units.values() {
                    let Some(uid) = u.get("Id").and_then(|v| v.as_i64()) else {
                        continue;
                    };
                    let opts = option_ids(u);
                    if let Some(loadout) = model::loadout(uid, &opts)
                        && loadout.nuke
                    {
                        let acc = nuke_acc
                            .entry((*player_id, loadout.country.clone()))
                            .or_default();
                        if seen_nuke_countries.insert(loadout.country.clone()) {
                            acc.seen_games += 1;
                            acc.weight += recency;
                        }
                        *acc.planes.entry(loadout.name).or_default() += recency;
                        acc.costs.insert(loadout.cost);
                    }
                }

                if !is_130_compatible(data) {
                    continue;
                }
                report_count += 1;
                let habit = habits.entry(*player_id).or_default();
                habit.0 += 1;
                let mut seen_units_this_game: HashSet<i64> = HashSet::new();
                let mut seen_planes_this_game: HashSet<(i64, Vec<i64>)> = HashSet::new();
                let mut seen_ground_this_game: HashSet<i64> = HashSet::new();

                for u in units.values() {
                    let Some(uid) = u.get("Id").and_then(|v| v.as_i64()) else {
                        continue;
                    };
                    let cost_opt = u.get("Cost").and_then(|v| v.as_i64());
                    let mut opts = option_ids(u);
                    if let Some(loadout) = model::loadout(uid, &opts) {
                        // 存活返航飞机（WasRefunded=true）在战报里会省略 Cost 字段；只要有 Cost 就校验一致，无 Cost 直接采纳目录造价。
                        if cost_opt.is_some_and(|cost| loadout.cost != cost) {
                            continue;
                        }
                        *country_votes.entry(loadout.country.clone()).or_default() += recency;
                        // 核弹机 CD 46 分钟，一局只可能用一次，完全不进常规 CD 追踪池。
                        if loadout.nuke {
                            continue;
                        }
                        if seen_units_this_game.insert(uid) {
                            let plane = habit.1.entry(uid).or_insert_with(|| PlaneHabit {
                                name: loadout.name.clone(),
                                country: loadout.country.clone(),
                                seen_games: 0,
                                weight: 0.0,
                            });
                            plane.seen_games += 1;
                            plane.weight += recency;
                        }
                        opts.sort_unstable();
                        if seen_planes_this_game.insert((uid, opts.clone())) {
                            let entry =
                                plane_map
                                    .entry((uid, opts))
                                    .or_insert_with(|| LoadoutEntry {
                                        loadout,
                                        weight: 0.0,
                                        seen_games: 0,
                                        players: HashSet::new(),
                                    });
                            entry.weight += recency;
                            entry.seen_games += 1;
                            entry.players.insert(*player_id);
                        }
                    } else if let Some(cost) = cost_opt
                        && seen_ground_this_game.insert(cost)
                    {
                        *non_plane_cost.entry(cost).or_default() += recency;
                    }
                }
            }
        }

        let country = country_hint.or_else(|| {
            country_votes
                .into_iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(c, _)| c)
        });

        // 每名玩家常带的机型：只算本局对面这个国家的，按新旧加权的出现场数排。
        let players: Vec<EnemyPlayerAir> = habits
            .into_iter()
            .filter_map(|(player_id, (games, planes))| {
                let mut list: Vec<(i64, PlaneHabit)> = planes
                    .into_iter()
                    .filter(|(_, plane)| country.as_ref().is_none_or(|c| plane.country == *c))
                    .collect();
                list.sort_by(|a, b| b.1.weight.total_cmp(&a.1.weight).then(a.0.cmp(&b.0)));
                let planes: Vec<EnemyPlayerPlane> = list
                    .into_iter()
                    .take(PLANES_PER_PLAYER)
                    .map(|(unit_id, plane)| EnemyPlayerPlane {
                        unit_id,
                        name: plane.name,
                        seen_games: plane.seen_games,
                    })
                    .collect();
                (!planes.is_empty()).then_some(EnemyPlayerAir {
                    player_id,
                    games,
                    planes,
                })
            })
            .collect();

        let mut nuke_costs: HashSet<i64> = HashSet::new();
        let mut nuke_rows: Vec<(f64, EnemyNukeSuspect)> = Vec::new();
        for ((player_id, nuke_country), acc) in nuke_acc {
            if let Some(ref c) = country
                && nuke_country != *c
            {
                continue;
            }
            nuke_costs.extend(acc.costs);
            let mut plane_pairs: Vec<(String, f64)> = acc.planes.into_iter().collect();
            plane_pairs.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let planes = plane_pairs.into_iter().map(|(name, _)| name).collect();
            let total_games = player_games
                .get(&player_id)
                .copied()
                .unwrap_or(acc.seen_games);
            nuke_rows.push((
                acc.weight,
                EnemyNukeSuspect {
                    player_id,
                    planes,
                    seen_games: acc.seen_games,
                    total_games,
                },
            ));
        }
        nuke_rows.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| b.1.seen_games.cmp(&a.1.seen_games))
                .then_with(|| a.1.player_id.cmp(&b.1.player_id))
        });
        let nuke_suspects: Vec<EnemyNukeSuspect> = nuke_rows.into_iter().map(|(_, s)| s).collect();

        let mut planes_by_cost: HashMap<i64, Vec<LoadoutEntry>> = HashMap::new();
        let mut all_entries: Vec<LoadoutEntry> = Vec::new();
        for entry in plane_map.into_values() {
            if let Some(ref c) = country
                && entry.loadout.country != *c
            {
                continue;
            }
            all_entries.push(entry.clone());
            planes_by_cost
                .entry(entry.loadout.cost)
                .or_default()
                .push(entry);
        }
        for list in planes_by_cost.values_mut() {
            list.sort_by(|a, b| {
                let sa = a.weight * (1.0 + 0.4 * a.players.len() as f64);
                let sb = b.weight * (1.0 + 0.4 * b.players.len() as f64);
                sb.total_cmp(&sa)
            });
        }

        all_entries.sort_by(|a, b| {
            let score = |e: &LoadoutEntry| -> f64 {
                let heavy_bonus = if e.loadout.cost >= 500 {
                    25.0
                } else if e.loadout.cost >= 350 {
                    8.0
                } else {
                    0.0
                };
                heavy_bonus + e.weight * (1.0 + 0.5 * e.players.len() as f64)
            };
            score(b).total_cmp(&score(a))
        });
        let mut seen_names = HashSet::new();
        let threats: Vec<EnemyThreat> = all_entries
            .into_iter()
            .filter(|e| seen_names.insert((e.loadout.unit_id, e.loadout.cost)))
            .take(5)
            .map(|e| EnemyThreat {
                unit_id: e.loadout.unit_id,
                name: e.loadout.name,
                cost: e.loadout.cost,
                destroyed: e.loadout.destroyed,
                out_of_ammo: e.loadout.out_of_ammo,
                options: e.loadout.options,
                seen_games: e.seen_games,
                players: e.players.len() as u32,
                nuke: false,
            })
            .collect();

        Self {
            country,
            report_count,
            planes_by_cost,
            non_plane_cost,
            nuke_costs,
            nuke_suspects,
            threats,
            players,
        }
    }
}

fn option_ids(unit: &serde_json::Value) -> Vec<i64> {
    unit.get("OptionIds")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|v| v.as_i64()).collect())
        .unwrap_or_default()
}

fn is_130_compatible(data: &serde_json::Map<String, serde_json::Value>) -> bool {
    let mut checked = 0u32;
    for player in data.values() {
        let Some(units) = player.get("UnitData").and_then(|u| u.as_object()) else {
            continue;
        };
        for u in units.values() {
            let (Some(uid), Some(cost)) = (
                u.get("Id").and_then(|v| v.as_i64()),
                u.get("Cost").and_then(|v| v.as_i64()),
            ) else {
                continue;
            };
            let opts = option_ids(u);
            if let Some(loadout) = model::loadout(uid, &opts) {
                if loadout.cost != cost {
                    return false;
                }
                checked += 1;
            }
        }
    }
    checked > 0
}

const INTEL_WEIGHT: f64 = 25.0;
const VISUAL_SPOTTED_WINDOW_MS: u64 = 12_000;
const VISUAL_DAMAGED_WINDOW_MS: u64 = 8_000;
const VISUAL_VANISH_WINDOW_MS: u64 = 6_000;

#[derive(Debug, Default)]
pub struct EnemyTracker {
    match_key: String,
    corpus: CorpusPrior,
    intel: EnemyIntel,
    spotted_now: u32,
    prev_spotted: u32,
    last_spotted_at: Option<u64>,
    last_damaged_at: Option<u64>,
    last_vanished_at: Option<u64>,
    /// 本局被用户手动点 × 纠正为误报的造价及次数：给该造价增加非空军先验惩罚，避免同价位地面单位反复误报。
    dismissed_costs: HashMap<i64, u32>,
    timers: Vec<EnemyTimer>,
    seq: u64,
}

impl EnemyTracker {
    pub fn set_corpus(&mut self, corpus: CorpusPrior) {
        self.corpus = corpus;
    }

    pub fn begin_match(&mut self, key: &str) -> bool {
        if self.match_key == key {
            return false;
        }
        self.match_key = key.to_owned();
        self.intel = EnemyIntel::default();
        self.spotted_now = 0;
        self.prev_spotted = 0;
        self.last_spotted_at = None;
        self.last_damaged_at = None;
        self.last_vanished_at = None;
        self.dismissed_costs.clear();
        self.timers.clear();
        self.seq = 0;
        true
    }

    /// 用户在下拉面板里点 × 删除一条误报的敌机计时，并把该造价在本局降权。
    pub fn dismiss_timer(&mut self, key: &str) -> bool {
        let Some(pos) = self.timers.iter().position(|t| t.key == key) else {
            return false;
        };
        let removed = self.timers.remove(pos);
        *self.dismissed_costs.entry(removed.cost).or_default() += 1;
        true
    }

    pub fn set_intel(&mut self, intel: EnemyIntel) {
        self.intel = intel;
    }

    pub fn observe_scan(&mut self, scan: EnemyAirScan, now: u64) -> bool {
        if scan.spotted > 0 {
            self.last_spotted_at = Some(now);
        }
        if scan.damaged > 0 {
            self.last_damaged_at = Some(now);
        }
        if scan.spotted < self.prev_spotted {
            self.last_vanished_at = Some(now);
        }
        self.prev_spotted = scan.spotted;
        let changed = self.spotted_now != scan.spotted;
        self.spotted_now = scan.spotted;
        changed
    }

    fn visual_boost(&self, now: u64) -> (f64, bool) {
        let damaged = self
            .last_damaged_at
            .is_some_and(|at| now.saturating_sub(at) <= VISUAL_DAMAGED_WINDOW_MS);
        let vanished = self
            .last_vanished_at
            .is_some_and(|at| now.saturating_sub(at) <= VISUAL_VANISH_WINDOW_MS);
        if damaged || vanished {
            return (4.5, true);
        }
        let spotted = self
            .last_spotted_at
            .is_some_and(|at| now.saturating_sub(at) <= VISUAL_SPOTTED_WINDOW_MS);
        if spotted {
            return (2.5, true);
        }
        (1.0, false)
    }

    pub fn observe_kill_jump(&mut self, value: i32, now: u64) -> Option<EnemyKillEvent> {
        if value < 70 || value % 5 != 0 {
            return None;
        }
        let cost = i64::from(value);
        // 敌方核弹机（1000 / 1400 / 1500 分）CD 为 46 分钟，击落不计 CD，也不应误拆为“常规飞机+地面混死”。
        if self.intel.nuke_costs.contains(&cost) || matches!(cost, 1000 | 1400 | 1500) {
            return None;
        }
        let (boost, visual_hit) = self.visual_boost(now);

        let mut plane_candidates: Vec<(Loadout, f64, bool)> = Vec::new();
        let mut known_in_intel = false;
        if let Some(entries) = self.intel.planes_by_cost.get(&cost) {
            known_in_intel = !entries.is_empty();
            for e in entries {
                let w = INTEL_WEIGHT * e.weight * (1.0 + 0.4 * e.players.len() as f64);
                plane_candidates.push((e.loadout.clone(), w, true));
            }
        }
        let countries: Vec<String> = match &self.intel.country {
            Some(c) => vec![c.clone()],
            None => vec!["USA".to_owned(), "Russia".to_owned()],
        };
        for c in &countries {
            if let Some(list) = self.corpus.planes.get(&(c.clone(), cost)) {
                for (loadout, count) in list {
                    if let Some(existing) = plane_candidates.iter_mut().find(|(l, _, _)| {
                        l.unit_id == loadout.unit_id && l.options == loadout.options
                    }) {
                        existing.1 += *count;
                    } else {
                        plane_candidates.push((loadout.clone(), *count, false));
                    }
                }
            }
        }

        let plane_mass: f64 = plane_candidates.iter().map(|(_, w, _)| *w).sum::<f64>() * boost;
        let dismiss_penalty =
            f64::from(self.dismissed_costs.get(&cost).copied().unwrap_or(0)) * 90.0;
        let ground_mass: f64 = self.intel.non_plane_cost.get(&cost).copied().unwrap_or(0.0)
            * INTEL_WEIGHT
            + self
                .corpus
                .non_plane_cost
                .get(&cost)
                .copied()
                .unwrap_or(0.0)
            + dismiss_penalty;
        let total = plane_mass + ground_mass;
        let plane_prob = if total > 0.0 { plane_mass / total } else { 0.0 };

        plane_candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
        if let Some((best, top_w, best_known)) = plane_candidates.first() {
            if best.nuke {
                return None;
            }
            let high_value_lock = cost >= 500 && plane_prob >= 0.60;
            let confirmed = high_value_lock
                || (known_in_intel
                    && *best_known
                    && plane_prob >= 0.65
                    && (visual_hit || plane_prob >= 0.80))
                || (plane_prob >= 0.86 && cost >= 220);
            let likely =
                !confirmed && known_in_intel && *best_known && cost >= 180 && plane_prob >= 0.48;

            if confirmed || likely {
                let confidence = if confirmed {
                    Confidence::Confirmed
                } else {
                    Confidence::Likely
                };
                // 统计同价位所有具备竞争力的候选挂载（权重 >= 首选 20%）的阵亡 CD 区间，坦诚呈现偏差范围。
                let (mut min_cd, mut max_cd) = (best.destroyed, best.destroyed);
                for (cand, w, _) in &plane_candidates {
                    if *w >= *top_w * 0.20 {
                        min_cd = min_cd.min(cand.destroyed);
                        max_cd = max_cd.max(cand.destroyed);
                    }
                }
                return Some(self.record_timer(
                    best,
                    (min_cd, max_cd),
                    value,
                    now,
                    confidence,
                    visual_hit,
                    false,
                ));
            }
        }

        if boost >= 2.5 && cost >= 250 {
            let mut best_mixed: Option<(&LoadoutEntry, f64)> = None;
            for (&plane_cost, entries) in &self.intel.planes_by_cost {
                if plane_cost < 200 || cost <= plane_cost {
                    continue;
                }
                let rem = cost - plane_cost;
                if rem < 30 || rem % 5 != 0 {
                    continue;
                }
                let rem_ground = self.intel.non_plane_cost.get(&rem).copied().unwrap_or(0.0)
                    + self.corpus.non_plane_cost.get(&rem).copied().unwrap_or(0.0);
                if rem_ground <= 0.0 {
                    continue;
                }
                if let Some(top) = entries.first() {
                    let score =
                        top.weight * (1.0 + 0.4 * top.players.len() as f64) * rem_ground.ln_1p();
                    if best_mixed.is_none_or(|(_, s)| score > s) {
                        best_mixed = Some((top, score));
                    }
                }
            }
            if let Some((entry, _)) = best_mixed {
                let loadout = entry.loadout.clone();
                let range = (loadout.destroyed, loadout.destroyed);
                return Some(self.record_timer(
                    &loadout,
                    range,
                    value,
                    now,
                    Confidence::Likely,
                    true,
                    true,
                ));
            }
        }

        None
    }

    #[allow(clippy::too_many_arguments)]
    fn record_timer(
        &mut self,
        loadout: &Loadout,
        cd_range: (i64, i64),
        jump: i32,
        now: u64,
        confidence: Confidence,
        visual_hit: bool,
        mixed_death: bool,
    ) -> EnemyKillEvent {
        self.seq += 1;
        let delay_ms = loadout.destroyed.max(0) as u64 * 1000;
        let min_ms = cd_range.0.max(0) as u64 * 1000;
        let max_ms = cd_range.1.max(0) as u64 * 1000;
        let timer = EnemyTimer {
            key: format!("enemy:{}:{}", loadout.unit_id, self.seq),
            unit_id: loadout.unit_id,
            name: loadout.name.clone(),
            cost: loadout.cost,
            options: loadout.options.clone(),
            started_at: now,
            ready_at: now + delay_ms,
            ready_at_min: now + min_ms,
            ready_at_max: now + max_ms,
            confidence,
            visual_hit,
        };
        self.timers.push(timer);
        if self.timers.len() > 12 {
            self.timers.remove(0);
        }
        EnemyKillEvent {
            unit_id: loadout.unit_id,
            cost: loadout.cost,
            jump,
            destroyed_secs: loadout.destroyed,
            confidence,
            visual_hit,
            mixed_death,
        }
    }

    pub fn prune(&mut self, now: u64) -> bool {
        let before = self.timers.len();
        self.timers.retain(|t| t.ready_at + READY_LINGER_MS > now);
        self.timers.len() != before
    }

    pub fn status(&self) -> EnemyStatus {
        EnemyStatus {
            country: self.intel.country.clone(),
            intel_reports: self.intel.report_count,
            spotted: self.spotted_now,
            nuke_suspects: self.intel.nuke_suspects.clone(),
            threats: self.intel.threats.clone(),
            players: self.intel.players.clone(),
            timers: self.timers.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_report(player_id: u64, units: &[serde_json::Value]) -> String {
        let mut map = serde_json::Map::new();
        for (i, u) in units.iter().enumerate() {
            map.insert(i.to_string(), u.clone());
        }
        serde_json::json!({
            "matchInfo": {
                "StartTime": 1700000000,
                "Data": {
                    player_id.to_string(): {
                        "Id": player_id,
                        "UnitData": map
                    }
                }
            }
        })
        .to_string()
    }

    #[test]
    fn enemy_intel_and_visual_fusion_locks_f22_kill_with_exact_loadout_cd() {
        let f22 = model::loadout(297, &[1977, 1978]).expect("F-22");
        assert_eq!(f22.cost, 395);
        let raw = fake_report(
            900101,
            &[
                serde_json::json!({"Id": 297, "Cost": 395, "OptionIds": [1977, 1978], "DeathTime": 100}),
                serde_json::json!({"Id": 99999, "Cost": 120, "OptionIds": [], "DeathTime": 120}),
            ],
        );
        let corpus = CorpusPrior::from_raw_reports([raw.as_str()]);
        let intel = EnemyIntel::build(&[(900101, vec![raw])], None);
        assert_eq!(intel.country.as_deref(), Some("USA"));
        assert_eq!(intel.threats.len(), 1);
        assert_eq!(intel.threats[0].name, "F-22 Raptor");
        // 名单里这名玩家的那一行：一场战报里带过 F-22。
        assert_eq!(
            intel.players,
            [EnemyPlayerAir {
                player_id: 900101,
                games: 1,
                planes: vec![EnemyPlayerPlane {
                    unit_id: 297,
                    name: "F-22 Raptor".to_owned(),
                    seen_games: 1,
                }],
            }]
        );

        let mut tracker = EnemyTracker::default();
        tracker.set_corpus(corpus);
        tracker.begin_match("m1");
        tracker.set_intel(intel);
        assert!(tracker.observe_kill_jump(120, 10_000).is_none());
        tracker.observe_scan(
            EnemyAirScan {
                spotted: 1,
                damaged: 1,
            },
            19_000,
        );
        let ev = tracker.observe_kill_jump(395, 20_000).expect("F-22 击落");
        assert_eq!(ev.unit_id, 297);
        assert_eq!(ev.destroyed_secs, f22.destroyed);
        assert_eq!(ev.confidence, Confidence::Confirmed);
        assert!(ev.visual_hit);
        assert!(!ev.mixed_death);
        tracker.observe_scan(
            EnemyAirScan {
                spotted: 0,
                damaged: 0,
            },
            24_000,
        );
        let mixed = tracker.observe_kill_jump(515, 25_000).expect("混死拆解");
        assert_eq!(mixed.unit_id, 297);
        assert!(mixed.mixed_death);

        // 用户点 × 删除一条误报计时并降权该造价
        let key = tracker.status().timers[0].key.clone();
        assert!(tracker.dismiss_timer(&key));
        assert_eq!(tracker.status().timers.len(), 1);
    }

    #[test]
    fn nuke_suspects_track_players_even_when_refunded_and_never_start_cd() {
        // 702 MiG-31K (S) 存活返航（WasRefunded=true，无 Cost 字段）+ 299 B-2 Nuke（美军阵营）
        let ru_refunded_nuke = fake_report(
            900101,
            &[
                serde_json::json!({"Id": 702, "OptionIds": [], "WasRefunded": true}),
                serde_json::json!({"Id": 44, "Cost": 225, "OptionIds": [], "DeathTime": 80}),
            ],
        );
        let us_nuke_other_game = fake_report(
            900102,
            &[serde_json::json!({"Id": 299, "OptionIds": [1083], "WasRefunded": true})],
        );
        let intel = EnemyIntel::build(
            &[
                (900101, vec![ru_refunded_nuke]),
                (900102, vec![us_nuke_other_game]),
            ],
            Some("Russia".to_owned()),
        );
        // 阵营锁定 Russia：仅预警带俄军核弹的 900101，不误报美军核弹玩家 900102
        assert_eq!(intel.nuke_suspects.len(), 1);
        assert_eq!(intel.nuke_suspects[0].player_id, 900101);
        assert_eq!(intel.nuke_suspects[0].planes, vec!["MiG-31K (S)"]);
        assert_eq!(intel.nuke_suspects[0].seen_games, 1);
        assert_eq!(intel.nuke_suspects[0].total_games, 1);
        // 核弹机不进入常规 threats 池
        assert!(intel.threats.iter().all(|t| !t.nuke));

        // 即使空中标亮且击杀值跳 1500（MiG-31K (S) 造价），也不创建 46 分钟 CD 计时
        let mut tracker = EnemyTracker::default();
        tracker.begin_match("m-nuke");
        tracker.set_intel(intel);
        tracker.observe_scan(
            EnemyAirScan {
                spotted: 1,
                damaged: 1,
            },
            19_000,
        );
        assert!(tracker.observe_kill_jump(1500, 20_000).is_none());
        assert!(tracker.status().timers.is_empty());
    }
}
