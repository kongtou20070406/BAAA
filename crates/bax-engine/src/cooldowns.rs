//! Per-copy deployment limits for the BA-Units 1.2.2.1 catalog.
use bax_batrace::model::{MatchInfo, MatchPlayer, UnitInstance};
use bax_core::PlayerId;
use bax_core::report::LoadoutStats;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::sync::LazyLock;

pub(crate) use bax_core::loadout::VERSION;
use bax_core::loadout::{Airframe, CATALOG, Unit, loadout_values};
// First locally observed 1.2.2.1 startup, Nov 17 at 02:31:26 UTC.
pub(crate) const FIRST_OBSERVED: i64 = 1_794_882_686;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct VersionWindow {
    observed_at: i64,
}

impl VersionWindow {
    pub(crate) fn for_game(version: Option<&str>, observed_at: i64) -> Option<Self> {
        (version == Some(VERSION)).then_some(Self { observed_at })
    }

    pub(crate) fn matches(self, recorded_version: Option<&str>, report: &MatchInfo) -> bool {
        if let Some(version) = recorded_version {
            return version == VERSION;
        }
        matches!((report.start_time, report.end_time), (Some(start), Some(end))
            if FIRST_OBSERVED <= start && start < end && end <= self.observed_at)
    }
}

static FIELDABLE: LazyLock<BTreeSet<i64>> = LazyLock::new(|| {
    CATALOG
        .pairs
        .iter()
        .flat_map(|pair| pair.keys().copied())
        .collect()
});

// Ranked 1.2.2.1 GameConfig: PlanesRefundFloor and PlanesDeathRefundMultiplier.
const PLANE_RETURN_FLOOR: i64 = 60;
const PLANE_DEATH_MULTIPLIER: f64 = 2.5;

fn plane_return_floor(id: i64, plane: &Airframe, options: &[i64]) -> f64 {
    let mut floor = PLANE_RETURN_FLOOR as f64 + plane.refund_modifier;
    let mut groups = BTreeSet::new();
    for option in options {
        let Some(upgrade) = CATALOG.options.get(option) else {
            continue;
        };
        if upgrade.owner != id || !groups.insert(upgrade.group) {
            // Keep only the universally valid return floor for a malformed loadout.
            return PLANE_RETURN_FLOOR as f64;
        }
        if let Some(plane_option) = CATALOG.wing_options.get(option) {
            floor += plane_option.refund_modifier;
        }
    }
    floor
}

pub(crate) fn report_loadout(id: i64, options: &[i64]) -> Option<LoadoutStats> {
    let (points, modifier) = loadout_values(id, CATALOG.units.get(&id)?, options)?;
    Some(LoadoutStats {
        points,
        death_cooldown_secs: configured_delay(id, options, points, modifier, false),
    })
}

/// 己方卡组单卡阵亡冷却数据的版本来源：严格按目录版本门控，避免拿 1.2.2.1 数值伪装 1.3.0 精确值。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum DeckCooldownSource {
    Exact130,
    Exact1221,
    VersionMismatch,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DeckCooldownEstimate {
    /// 仅当版本匹配（1.2.2.1）时给出精确阵亡冷却秒数；版本不匹配时置 None，参考值另见 `reference_secs`。
    pub death_cooldown_secs: Option<i64>,
    /// 1.2.2.1 目录下的参考阵亡冷却（用于版本不匹配时显式标注“旧版参考”）。
    pub reference_secs: Option<i64>,
    pub catalog_points: Option<i64>,
    pub source: DeckCooldownSource,
    pub catalog_version: String,
    pub note: Option<String>,
}

/// 查询非固定翼（地面/直升机）单位的阵亡冷却：严格按 `bax_core::loadout::VERSION` ("1.2.2.1") 做版本门控。
pub fn ground_or_heli_death_cooldown(
    unit_id: i64,
    option_ids: &[i64],
    live_game_version: Option<&str>,
) -> DeckCooldownEstimate {
    let catalog_version = VERSION.to_owned();
    let Some(unit) = CATALOG.units.get(&unit_id) else {
        return DeckCooldownEstimate {
            death_cooldown_secs: None,
            reference_secs: None,
            catalog_points: None,
            source: DeckCooldownSource::Unknown,
            catalog_version,
            note: Some("未收录于 1.2.2.1 冷却目录".to_owned()),
        };
    };
    let Some((points, modifier)) = loadout_values(unit_id, unit, option_ids) else {
        return DeckCooldownEstimate {
            death_cooldown_secs: None,
            reference_secs: None,
            catalog_points: None,
            source: DeckCooldownSource::VersionMismatch,
            catalog_version,
            note: Some(format!(
                "挂载选项超出 {VERSION} 目录，暂不估算地面/直升机冷却"
            )),
        };
    };
    let delay = configured_delay(unit_id, option_ids, points, modifier, false);
    if live_game_version == Some(VERSION) {
        DeckCooldownEstimate {
            death_cooldown_secs: delay,
            reference_secs: delay,
            catalog_points: Some(points),
            source: DeckCooldownSource::Exact1221,
            catalog_version,
            note: None,
        }
    } else {
        let live_label = live_game_version.unwrap_or("未知/1.3.x");
        DeckCooldownEstimate {
            death_cooldown_secs: None,
            reference_secs: delay,
            catalog_points: Some(points),
            source: DeckCooldownSource::VersionMismatch,
            catalog_version,
            note: Some(format!(
                "冷却目录版本 {VERSION} 与当前游戏 {live_label} 不一致，仅作参考"
            )),
        }
    }
}

fn death_delay(id: i64, unit: &Unit, options: &[i64]) -> Option<i64> {
    let (cost, modifier) = loadout_values(id, unit, options)?;
    configured_delay(id, options, cost, modifier, true)
}

fn configured_delay(
    id: i64,
    options: &[i64],
    cost: i64,
    modifier: f64,
    allow_lower_bound: bool,
) -> Option<i64> {
    if let Some(plane) = CATALOG.aircraft.get(&id) {
        let refund = plane_return_floor(id, plane, options);
        let mut pylons = BTreeMap::<usize, f64>::new();
        for upgrade in options.iter().filter_map(|o| CATALOG.wing_options.get(o)) {
            for &(slot, power) in &upgrade.pylons {
                // STB may list options in a different order. If two groups
                // write one mount, give the player the shorter legal delay.
                if !allow_lower_bound
                    && pylons.get(&slot).is_some_and(|previous| *previous != power)
                {
                    return None;
                }
                pylons
                    .entry(slot)
                    .and_modify(|p| *p = p.min(power))
                    .or_insert(power);
            }
        }
        let resupply = (plane.fixed_ammo_power + pylons.values().sum::<f64>()).powf(1. / 5.);
        return Some(
            ((refund + resupply) * PLANE_DEATH_MULTIPLIER + modifier)
                .max(1.)
                .floor() as i64,
        );
    }
    Some((420. + 1.5 * cost as f64 + modifier).max(0.).floor() as i64)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Hit {
    pub unit: i64,
    pub capacity: usize,
    pub spawn: i64,
    pub earliest: i64,
}
impl Hit {
    pub(crate) fn detail(&self) -> String {
        let name = CATALOG
            .units
            .get(&self.unit)
            .map_or("未知单位", |u| &u.name);
        let clock = |s: i64| format!("{}:{:02}", s / 60, s % 60);
        format!(
            "{name} · 最多 {} 份 · {} 出动，最早 {} 可用 · 至少提前 {} 秒",
            self.capacity,
            clock(self.spawn),
            clock(self.earliest),
            self.earliest - self.spawn
        )
    }
}
pub(crate) type Hits = BTreeMap<PlayerId, Hit>;

// Each interval is the shortest occupancy consistent with the recorded evidence.
fn strongest_overlap(mut intervals: Vec<(i64, i64)>, cap: usize, unit: i64) -> Option<Hit> {
    if cap == 0 || intervals.len() <= cap {
        return None;
    }
    intervals.sort_unstable(); // Same-second instantaneous demands first.
    let mut busy = BinaryHeap::<Reverse<i64>>::new();
    let mut best: Option<Hit> = None;
    for (spawn, release) in intervals {
        while busy.peek().is_some_and(|r| r.0 <= spawn) {
            busy.pop();
        }
        if busy.len() >= cap {
            // At least cap prior copies are blocked even in the most generous schedule.
            let earliest = busy.peek().expect("positive capacity").0;
            if best
                .as_ref()
                .is_none_or(|h| earliest - spawn > h.earliest - h.spawn)
            {
                best = Some(Hit {
                    unit,
                    capacity: cap,
                    spawn,
                    earliest,
                });
            }
        }
        if release > spawn {
            busy.push(Reverse(release));
        }
    }
    best
}

fn player_hit(player: &MatchPlayer, start: i64, end: i64) -> Option<Hit> {
    let mut groups: BTreeMap<i64, Vec<&UnitInstance>> = BTreeMap::new();
    for u in player.unit_data.values() {
        if let Some(id) = u.id
            && FIELDABLE.contains(&id)
        {
            groups.entry(id).or_default().push(u);
        }
    }
    let pairs: Vec<_> = CATALOG
        .pairs
        .iter()
        .filter(|pair| groups.keys().all(|id| pair.contains_key(id)))
        .collect();
    let mut best: Option<Hit> = None;
    for (id, units) in groups {
        let capacity = pairs
            .iter()
            .filter_map(|pair| pair.get(&id))
            .max()
            .copied()?;
        if units.len() <= capacity {
            continue;
        }
        let unit = CATALOG.units.get(&id)?;
        let intervals = units
            .into_iter()
            .filter_map(|u| {
                let spawn = u.spawn_time.filter(|t| (start..=end).contains(t))?;
                let release = match u.death_time.filter(|t| (spawn..=end).contains(t)) {
                    Some(death) if u.was_refunded != Some(true) => {
                        (death - start) + death_delay(id, unit, &u.option_ids).unwrap_or(0) - 1
                    } // unix-second rounding
                    // STB omits the return time, HP and remaining ammo. Give
                    // the player the earliest possible undamaged, full-ammo RTB.
                    _ if u.was_refunded == Some(true) => {
                        let floor = CATALOG
                            .aircraft
                            .get(&id)
                            .map_or(0., |p| plane_return_floor(id, p, &u.option_ids));
                        spawn - start + floor.floor() as i64 - 1
                    }
                    _ => spawn - start,
                };
                Some((spawn - start, release.max(spawn - start)))
            })
            .collect();
        if let Some(hit) = strongest_overlap(intervals, capacity, id)
            && best
                .as_ref()
                .is_none_or(|h| hit.earliest - hit.spawn > h.earliest - h.spawn)
        {
            best = Some(hit);
        }
    }
    best
}

pub(crate) fn analyze(m: &MatchInfo) -> Hits {
    let mut hits = Hits::new();
    let (Some(start), Some(end)) = (m.start_time, m.end_time) else {
        return hits;
    };
    if start <= 0 || end <= start || end - start > 86400 {
        return hits;
    }
    for (id, p) in m.players() {
        // Transfers do not carry a timestamp. Do not reconstruct cooldowns
        // across a possible disconnect on the affected side.
        if m.players().any(|(_, o)| {
            o.team() == p.team() && (o.deserter == Some(true) || !o.transferred_units.is_empty())
        }) {
            continue;
        }
        if let Some(hit) = player_hit(p, start, end) {
            hits.insert(id, hit);
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_version_takes_precedence_over_report_dates() {
        let first = FIRST_OBSERVED;
        let last = first + 3600;
        let window = VersionWindow::for_game(Some(VERSION), last).expect("matching game version");
        let report = |start_time, end_time| MatchInfo {
            start_time,
            end_time,
            ..MatchInfo::default()
        };
        let inside = report(Some(first), Some(last));
        assert!(window.matches(None, &inside));
        assert!(!window.matches(Some("1.2.2"), &inside));
        let earlier = report(Some(first - 60), Some(first - 1));
        assert!(window.matches(Some(VERSION), &earlier));
        for unconfirmed in [
            earlier,
            report(None, Some(last)),
            report(Some(first), None),
            report(Some(last), Some(first)),
            report(Some(first), Some(first)),
        ] {
            assert!(!window.matches(None, &unconfirmed));
        }
    }

    #[test]
    fn independent_copies_and_uncertain_exits() {
        let check = |intervals| strongest_overlap(intervals, 2, 391);
        assert!(check(vec![(0, 914), (1, 1034), (914, 914)]).is_none());
        assert_eq!(
            check(vec![(0, 914), (1, 1034), (890, 890)])
                .expect("valid test fixture")
                .earliest,
            914
        );
        assert!(check(vec![(0, 0), (0, 0), (0, 910)]).is_none());
    }
    #[test]
    fn complete_unit_history_checks_separate_copies_and_reconnection() {
        use serde_json::json;
        let mut m: MatchInfo = serde_json::from_value(json!({
            "StartTime":1000, "EndTime":4000,
            "Data":{"1":{"Id":1,"UnitData":{
                "a":{"Id":391,"OptionIds":[1804,1807],"SpawnTime":1000,"DeathTime":1300},
                "b":{"Id":391,"OptionIds":[1804,1807],"SpawnTime":1001,"DeathTime":1420},
                "c":{"Id":391,"OptionIds":[1804,1807],"SpawnTime":1890,"WasRefunded":true}
            }}, "2":{"Id":2,"TeamId":1,"Deserter":true}}
        }))
        .expect("valid test fixture");
        let hit = analyze(&m)
            .remove(&PlayerId(1))
            .expect("valid test fixture");
        assert_eq!((hit.capacity, hit.spawn, hit.earliest), (2, 890, 914));
        let other = m.data.get_mut("2").expect("valid test fixture");
        other.team_id = None;
        assert!(analyze(&m).is_empty());
        m.data.remove("2");
        let unit = m
            .data
            .get_mut("1")
            .expect("valid test fixture")
            .unit_data
            .get_mut("c")
            .expect("valid test fixture");
        unit.spawn_time = Some(1914);
        assert!(analyze(&m).is_empty());
    }

    #[test]
    fn raptor_recovery_and_death_have_different_earliest_returns() {
        let loadout = [1061, 1066];
        assert_eq!(
            report_loadout(297, &loadout),
            Some(LoadoutStats {
                points: 345,
                death_cooldown_secs: Some(590)
            })
        );
        assert_eq!(report_loadout(297, &[1061]), None);
        assert_eq!(
            plane_return_floor(297, &CATALOG.aircraft[&297], &loadout),
            60.
        );
        let mut player: MatchPlayer = serde_json::from_value(serde_json::json!({
            "Id": 1,
            "UnitData": {
                "a": {"Id":297, "OptionIds":loadout, "SpawnTime":1000, "WasRefunded":true},
                "b": {"Id":297, "OptionIds":loadout, "SpawnTime":1001, "DeathTime":1030},
                "c": {"Id":297, "OptionIds":loadout, "SpawnTime":1059}
            }
        }))
        .expect("valid plane fixture");
        // Two Raptor copies. The third spawn is legal after an
        // immediate full-ammo return, with one second of rounding tolerance.
        assert!(player_hit(&player, 1000, 3000).is_none());
        let first = player.unit_data.get_mut("a").expect("first Raptor");
        first.was_refunded = None;
        first.death_time = Some(1020);
        let hit = player_hit(&player, 1000, 3000).expect("Raptor still on death cooldown");
        assert_eq!((hit.capacity, hit.spawn, hit.earliest), (2, 59, 609));
    }

    #[test]
    fn verified_loadouts_and_attached_transports() {
        for (id, opts, secs) in [
            (398, vec![], 270),
            (63, vec![1472], 420),
            (125, vec![1496], 585),
            (391, vec![1804, 1807], 615),
            (391, vec![1805, 1807], 1090),
        ] {
            assert_eq!(death_delay(id, &CATALOG.units[&id], &opts), Some(secs));
        }
        assert_eq!(death_delay(391, &CATALOG.units[&391], &[1805]), None);
        assert_eq!(
            death_delay(297, &CATALOG.units[&297], &[1066, 1061]),
            Some(590)
        );
        assert_eq!(death_delay(297, &CATALOG.units[&297], &[1061]), None);
        assert!(
            CATALOG
                .pairs
                .iter()
                .any(|p| p.get(&3).is_some_and(|&n| n > 8))
        );
        assert_eq!(
            CATALOG.pairs.iter().filter_map(|p| p.get(&11)).max(),
            Some(&2)
        );
    }

    #[test]
    fn ground_cooldown_is_strictly_version_gated() {
        // 1.2.2.1 匹配时给出精确阵亡冷却
        let exact = ground_or_heli_death_cooldown(63, &[1472], Some(VERSION));
        assert_eq!(exact.source, DeckCooldownSource::Exact1221);
        assert_eq!(exact.death_cooldown_secs, Some(420));

        // 1.3.0 时显式标为 VersionMismatch，不把旧版数值伪装成当前精确值
        let mismatch = ground_or_heli_death_cooldown(63, &[1472], Some("1.3.0.1"));
        assert_eq!(mismatch.source, DeckCooldownSource::VersionMismatch);
        assert_eq!(mismatch.death_cooldown_secs, None);
        assert_eq!(mismatch.reference_secs, Some(420));
        assert!(mismatch.note.as_deref().unwrap_or("").contains("1.2.2.1"));

        // 未知单位返回 Unknown
        let unknown = ground_or_heli_death_cooldown(999_999, &[], Some("1.3.0.1"));
        assert_eq!(unknown.source, DeckCooldownSource::Unknown);
        assert_eq!(unknown.death_cooldown_secs, None);
    }
}
