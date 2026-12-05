//! 排位模式的计分规则，以及由一次 HUD 读数推出的战况与提示。
//!
//! 规则取自 1.3.0 排位回放里的服务器数据（4 场 5v5）：占点分每秒变化一次，朝着
//! “领先点数 × 200”滑动；阶段结束时按占点分和击杀领先量各给最多 3 颗星。

use std::collections::BTreeMap;

use serde::Serialize;

/// 每领先一个点对应的占点分，也是相邻两颗占点星的间隔。
pub const STEP: i32 = 200;
pub const MAX_SCORE: i32 = 3 * STEP;
pub const PHASE_SECS: u32 = 900;
/// 10 人对局里每颗击杀星需要的领先量。
pub const KILL_STEP: i32 = 1000;
/// 离得失一颗击杀星不到这么多时提示。
pub const KILL_MARGIN: i32 = 200;
/// 阶段结束前这么多秒开始提示。
pub const ALERT_WINDOW_SECS: u32 = 120;

/// 一秒之后的占点分。`lead` 是己方点数减对方点数，中立点不算。
pub fn conquest_step(score: i32, lead: i32) -> i32 {
    let lead = lead.max(0);
    let target = STEP * lead;
    let next = if score < target {
        score + lead - score / STEP
    } else if score > target {
        score - ((score + STEP - 1) / STEP - lead)
    } else {
        score
    };
    next.clamp(0, MAX_SCORE)
}

pub fn conquest_stars(score: i32) -> u8 {
    (score / STEP).clamp(0, 3) as u8
}

/// 领先点数不变时，`secs` 秒后的占点分。
pub fn conquest_after(mut score: i32, lead: i32, secs: u32) -> i32 {
    for _ in 0..secs {
        let next = conquest_step(score, lead);
        if next == score {
            break;
        }
        score = next;
    }
    score
}

/// 领先点数不变时，占点星数第一次变化发生在多少秒后、变成几颗；`within` 秒内不变则没有。
pub fn next_star_change(mut score: i32, lead: i32, within: u32) -> Option<StarChange> {
    let stars = conquest_stars(score);
    for secs in 1..=within {
        let next = conquest_step(score, lead);
        if next == score {
            return None;
        }
        score = next;
        if conquest_stars(score) != stars {
            return Some(StarChange {
                secs,
                stars: conquest_stars(score),
            });
        }
    }
    None
}

/// 击杀领先量对应的净星数：正数是己方的星，负数是对方的星。
pub fn kill_stars(lead: i32) -> i32 {
    (lead / KILL_STEP).clamp(-3, 3)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct StarChange {
    pub secs: u32,
    pub stars: u8,
}

/// HUD 上一方的读数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideReading {
    pub conquest: i32,
    pub destroyed: i32,
    pub zones: u8,
}

/// 一次完整的 HUD 读数。`own` 是蓝色一方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    /// 整场剩余秒数。
    pub remaining: u32,
    pub own: SideReading,
    pub enemy: SideReading,
}

/// 目标区的地图归属。顶栏提供各色总数，混色时用小地图轮廓确定目标 UID。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum ObjectiveState {
    Ally,
    Enemy,
    Neutral,
}

impl ObjectiveState {
    pub(super) fn index(self) -> usize {
        match self {
            Self::Ally => 0,
            Self::Enemy => 1,
            Self::Neutral => 2,
        }
    }
}

pub type ObjectiveStates = BTreeMap<u32, ObjectiveState>;

/// 两次读数之间的变化是否说得通：计时只会往前走，同一阶段内击杀值不会减少，占点分每秒最多变几分。
///
/// 用来挡掉偶尔认错一个数字的读数；拖动回放进度这类真正的跳变，会在下一次读数时被认可。
pub fn follows(previous: &Reading, next: &Reading) -> bool {
    let elapsed = i64::from(previous.remaining) - i64::from(next.remaining);
    if !(0..=30).contains(&elapsed) {
        return false;
    }
    let phase = |remaining: u32| remaining.saturating_sub(1) / PHASE_SECS;
    if phase(previous.remaining) != phase(next.remaining) {
        // 阶段结算会把占点分和击杀值清零
        return true;
    }
    let side = |before: &SideReading, after: &SideReading| {
        (0..=5000).contains(&(after.destroyed - before.destroyed))
            && i64::from((after.conquest - before.conquest).abs()) <= 6 * elapsed.max(1) + 4
    };
    side(&previous.own, &next.own) && side(&previous.enemy, &next.enemy)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum Alert {
    /// 再多一点净击杀就能多拿一颗星，或打掉对方一颗。
    GetKills,
    /// 再多一点战损就会丢一颗星，或送对方一颗。
    LimitLosses,
    /// 现在改变一个点的归属，阶段结束时对方会少一颗占点星，或己方多一颗。
    RushZone,
    /// 现在丢一个点，阶段结束时己方会少一颗占点星。
    HoldZone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SideStatus {
    pub conquest: i32,
    pub destroyed: i32,
    pub zones: u8,
    pub conquest_stars: u8,
    /// 维持现状时，本阶段内占点星数的下一次变化。
    pub conquest_change: Option<StarChange>,
    /// 维持现状到阶段结束时的占点星数。
    pub conquest_stars_at_end: u8,
    pub kill_stars: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct BattleStatus {
    /// 1 到 3。
    #[cfg_attr(feature = "ts", ts(type = "1 | 2 | 3"))]
    pub phase: u8,
    /// 旧版字段，与 phaseRemainingSecs 同值。
    pub phase_remaining: u32,
    pub phase_remaining_secs: u32,
    pub remaining: u32,
    pub own: SideStatus,
    pub enemy: SideStatus,
    /// 当前地图 map.json 的目标区 UID（JSON 对象键）。无法确认的点省略。
    #[cfg_attr(feature = "ts", ts(as = "BTreeMap<u32, ObjectiveState>"))]
    pub objective_states: ObjectiveStates,
    /// 己方击杀值减对方击杀值。
    pub kill_lead: i32,
    /// 净击杀再涨这么多，星数就向己方有利的方向变一颗；已经封顶时没有。
    pub kill_need: Option<i32>,
    /// 净击杀再跌超过这么多，星数就向对方有利的方向变一颗；已经封底时没有。
    pub kill_spare: Option<i32>,
    pub alert_window: bool,
    pub alerts: Vec<Alert>,
    /// 0 表示刚从画面上读到；HUD 被挡住时是距上一次读到的秒数，此时各项数值是按规则推算的。
    pub stale_secs: u32,
}

fn side(reading: SideReading, lead: i32, kill_lead: i32, phase_remaining: u32) -> SideStatus {
    SideStatus {
        conquest: reading.conquest,
        destroyed: reading.destroyed,
        zones: reading.zones,
        conquest_stars: conquest_stars(reading.conquest),
        conquest_change: next_star_change(reading.conquest, lead, phase_remaining),
        conquest_stars_at_end: conquest_stars(conquest_after(
            reading.conquest,
            lead,
            phase_remaining,
        )),
        kill_stars: kill_stars(kill_lead).max(0) as u8,
    }
}

pub fn status(reading: Reading) -> BattleStatus {
    let battle_elapsed = (3 * PHASE_SECS).saturating_sub(reading.remaining);
    let phase = (battle_elapsed / PHASE_SECS).min(2) as u8 + 1;
    let phase_remaining = if reading.remaining == 0 {
        0
    } else {
        (reading.remaining - 1) % PHASE_SECS + 1
    };
    let lead = i32::from(reading.own.zones) - i32::from(reading.enemy.zones);
    let kill_lead = reading.own.destroyed - reading.enemy.destroyed;
    let net = kill_stars(kill_lead);
    // 星数在 ±1000 的整数倍处变化，正负两侧的边界不对称，直接按定义找。
    let kill_need = (1..=2 * KILL_STEP)
        .find(|x| kill_stars(kill_lead + x) > net)
        .filter(|_| net < 3);
    let kill_spare = (0..2 * KILL_STEP)
        .take_while(|x| kill_stars(kill_lead - x) == net)
        .last()
        .filter(|_| net > -3);
    let own = side(reading.own, lead, kill_lead, phase_remaining);
    let enemy = side(reading.enemy, -lead, -kill_lead, phase_remaining);

    let alert_window = phase_remaining <= ALERT_WINDOW_SECS && reading.remaining > 0;
    let mut alerts = Vec::new();
    if alert_window {
        if kill_stars(kill_lead + KILL_MARGIN) > net {
            alerts.push(Alert::GetKills);
        }
        if kill_stars(kill_lead - KILL_MARGIN) < net {
            alerts.push(Alert::LimitLosses);
        }
        let stars_at_end =
            |score: i32, lead: i32| conquest_stars(conquest_after(score, lead, phase_remaining));
        let enemy_cut =
            stars_at_end(reading.enemy.conquest, -lead - 1) < enemy.conquest_stars_at_end;
        let own_gain = stars_at_end(reading.own.conquest, lead + 1) > own.conquest_stars_at_end;
        if enemy_cut || own_gain {
            alerts.push(Alert::RushZone);
        }
        if stars_at_end(reading.own.conquest, lead - 1) < own.conquest_stars_at_end {
            alerts.push(Alert::HoldZone);
        }
    }
    BattleStatus {
        phase,
        phase_remaining,
        phase_remaining_secs: phase_remaining,
        remaining: reading.remaining,
        own,
        enemy,
        objective_states: ObjectiveStates::new(),
        kill_lead,
        kill_need,
        kill_spare,
        alert_window,
        alerts,
        stale_secs: 0,
    }
}

/// HUD 被挡住时按规则把上一次读数往后推 `secs` 秒：计时照走，占点分按当时的点数滑动，
/// 击杀值保持不变；跨过阶段结算时占点分和击杀值清零。部署阶段计时不走，读数原样返回。
pub fn advance(mut reading: Reading, secs: u32) -> Reading {
    if reading.remaining >= 3 * PHASE_SECS {
        return reading;
    }
    for _ in 0..secs {
        if reading.remaining == 0 {
            break;
        }
        reading.remaining -= 1;
        if reading.remaining > 0 && reading.remaining % PHASE_SECS == 0 {
            for side in [&mut reading.own, &mut reading.enemy] {
                side.conquest = 0;
                side.destroyed = 0;
            }
            continue;
        }
        let lead = i32::from(reading.own.zones) - i32::from(reading.enemy.zones);
        reading.own.conquest = conquest_step(reading.own.conquest, lead);
        reading.enemy.conquest = conquest_step(reading.enemy.conquest, -lead);
    }
    reading
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(remaining: u32, own: (i32, i32, u8), enemy: (i32, i32, u8)) -> Reading {
        let side = |(conquest, destroyed, zones)| SideReading {
            conquest,
            destroyed,
            zones,
        };
        Reading {
            remaining,
            own: side(own),
            enemy: side(enemy),
        }
    }

    /// 回放里服务器逐秒下发的占点分：领先 1、2、3、4 个点时的涨速，过 200 后少 1。
    #[test]
    fn conquest_score_follows_the_recorded_server_rates() {
        assert_eq!(conquest_step(2, 1), 3);
        assert_eq!(conquest_step(7, 2), 9);
        assert_eq!(conquest_step(47, 3), 50);
        assert_eq!(conquest_step(65, 4), 69);
        assert_eq!(conquest_step(201, 4), 204);
        assert_eq!(conquest_step(333, 5), 337);
        assert_eq!(conquest_step(401, 5), 404);
        assert_eq!(conquest_step(554, 6), 558);
        assert_eq!(conquest_step(598, 6), 600);
        assert_eq!(conquest_step(600, 6), 600);
    }

    #[test]
    fn score_stops_at_the_target_and_falls_when_the_lead_shrinks() {
        assert_eq!(conquest_step(200, 1), 200);
        assert_eq!(conquest_step(600, 3), 600);
        // 领先从 3 掉到 2：每秒掉 1 分，到 400 停住。
        assert_eq!(conquest_step(600, 2), 599);
        assert_eq!(conquest_step(552, 2), 551);
        assert_eq!(conquest_step(400, 2), 400);
        // 没有领先时一直掉到 0。
        assert_eq!(conquest_step(122, 0), 121);
        assert_eq!(conquest_step(26, -1), 25);
        assert_eq!(conquest_step(0, -2), 0);
        // 差两档时每秒掉 2 分。
        assert_eq!(conquest_step(600, 1), 598);
    }

    #[test]
    fn a_neutralised_zone_costs_the_star_within_a_second() {
        assert_eq!(conquest_stars(200), 1);
        assert_eq!(conquest_stars(conquest_step(200, 0)), 0);
        assert_eq!(
            next_star_change(200, 0, 60),
            Some(StarChange { secs: 1, stars: 0 })
        );
    }

    #[test]
    fn time_to_the_next_star_matches_the_rates() {
        assert_eq!(
            next_star_change(0, 1, 900),
            Some(StarChange {
                secs: 200,
                stars: 1
            })
        );
        assert_eq!(
            next_star_change(100, 2, 900),
            Some(StarChange { secs: 50, stars: 1 })
        );
        // 200 到 400 在领先 2 时每秒 1 分。
        assert_eq!(
            next_star_change(200, 2, 900),
            Some(StarChange {
                secs: 200,
                stars: 2
            })
        );
        assert_eq!(next_star_change(0, 1, 120), None);
        assert_eq!(next_star_change(200, 1, 900), None);
        assert_eq!(next_star_change(0, 0, 900), None);
    }

    #[test]
    fn phases_are_counted_from_the_time_remaining() {
        let at = |remaining| {
            let s = status(reading(remaining, (0, 0, 0), (0, 0, 0)));
            assert_eq!(s.phase_remaining_secs, s.phase_remaining);
            (s.phase, s.phase_remaining)
        };
        assert_eq!(at(2700), (1, 900));
        assert_eq!(at(1826), (1, 26));
        assert_eq!(at(1801), (1, 1));
        assert_eq!(at(1800), (2, 900));
        assert_eq!(at(900), (3, 900));
        assert_eq!(at(1), (3, 1));
        assert_eq!(at(0), (3, 0));
    }

    #[test]
    fn kill_alerts_fire_only_near_a_threshold_and_late_in_the_phase() {
        let alerts =
            |remaining, own, enemy| status(reading(remaining, (0, own, 5), (0, enemy, 5))).alerts;
        assert_eq!(alerts(1900, 5850, 5000), [Alert::GetKills]);
        assert_eq!(alerts(1900, 6100, 5000), [Alert::LimitLosses]);
        // 对方差一点得星，或者刚过线。
        assert_eq!(alerts(1900, 5000, 5850), [Alert::LimitLosses]);
        assert_eq!(alerts(1900, 5000, 6100), [Alert::GetKills]);
        assert_eq!(alerts(1900, 5500, 5000), []);
        // 还没到最后两分钟。
        assert_eq!(alerts(2000, 5850, 5000), []);
        // 已经 3 星封顶，多打也没有新的星。
        assert_eq!(alerts(1900, 8100, 5000), [Alert::LimitLosses]);
        assert_eq!(alerts(1900, 9500, 5000), []);
    }

    #[test]
    fn kill_distances_are_reported_for_both_directions() {
        let s = status(reading(2500, (0, 6100, 5), (0, 5000, 5)));
        assert_eq!(
            (s.kill_lead, s.kill_need, s.kill_spare),
            (1100, Some(900), Some(100))
        );
        assert_eq!((s.own.kill_stars, s.enemy.kill_stars), (1, 0));
        let s = status(reading(2500, (0, 5000, 5), (0, 6100, 5)));
        // 对方的星在领先量回到 1000 以内才掉，所以要多打 101。
        assert_eq!(
            (s.kill_lead, s.kill_need, s.kill_spare),
            (-1100, Some(101), Some(899))
        );
        assert_eq!((s.own.kill_stars, s.enemy.kill_stars), (0, 1));
        let s = status(reading(2500, (0, 9000, 5), (0, 5000, 5)));
        assert_eq!((s.kill_need, s.kill_spare), (None, Some(1000)));
    }

    #[test]
    fn zone_alerts_follow_what_a_single_zone_would_change_by_the_phase_end() {
        // 对方多一个点、停在 200：踩白一个点它就掉星。
        let s = status(reading(1860, (0, 0, 4), (200, 0, 5)));
        assert_eq!(s.alerts, [Alert::RushZone]);
        assert_eq!(s.enemy.conquest_stars_at_end, 1);
        // 反过来：己方多一个点、停在 200。
        let s = status(reading(1860, (200, 0, 5), (0, 0, 4)));
        assert_eq!(s.alerts, [Alert::HoldZone]);
        // 对方多两个点、只有 200 分：少一个点仍然领先一个，星保得住。
        let s = status(reading(1860, (0, 0, 3), (200, 0, 5)));
        assert_eq!(s.alerts, []);
        // 己方 120 分领先一个点，剩 60 秒到不了 200；多占一个点每秒 2 分就能到。
        let s = status(reading(1860, (120, 0, 5), (0, 0, 4)));
        assert_eq!(s.own.conquest_stars_at_end, 0);
        assert_eq!(s.alerts, [Alert::RushZone]);
        // 阶段中段不提示。
        let s = status(reading(2300, (0, 0, 4), (200, 0, 5)));
        assert_eq!(s.alerts, []);
    }

    #[test]
    fn a_reading_must_follow_from_the_previous_one() {
        let base = reading(2000, (150, 5400, 5), (0, 4680, 4));
        assert!(follows(&base, &reading(1999, (151, 5400, 5), (0, 4680, 4))));
        assert!(follows(&base, &reading(1997, (153, 5545, 4), (0, 4940, 4))));
        // 认错一个数字：击杀值变小，或占点分一秒跳了几十。
        assert!(!follows(
            &base,
            &reading(1999, (151, 3400, 5), (0, 4680, 4))
        ));
        assert!(!follows(
            &base,
            &reading(1999, (191, 5400, 5), (0, 4680, 4))
        ));
        // 计时倒退或跳得太远。
        assert!(!follows(
            &base,
            &reading(2005, (150, 5400, 5), (0, 4680, 4))
        ));
        assert!(!follows(
            &base,
            &reading(1700, (150, 5400, 5), (0, 4680, 4))
        ));
        // 跨过阶段结算：数值清零是正常的。
        let end = reading(1801, (200, 6100, 5), (0, 5000, 4));
        assert!(follows(&end, &reading(1799, (2, 0, 5), (0, 0, 4))));
    }

    #[test]
    fn the_projection_reports_when_a_star_arrives_or_is_out_of_reach() {
        let s = status(reading(2000, (150, 0, 5), (0, 0, 4)));
        assert_eq!(
            s.own.conquest_change,
            Some(StarChange { secs: 50, stars: 1 })
        );
        assert_eq!(s.own.conquest_stars_at_end, 1);
        let s = status(reading(1830, (150, 0, 5), (0, 0, 4)));
        assert_eq!(s.own.conquest_change, None);
        assert_eq!(s.own.conquest_stars_at_end, 0);
    }

    #[test]
    fn a_hidden_hud_is_extrapolated_by_the_rules() {
        let seen = reading(2000, (150, 1375, 5), (0, 200, 4));
        let later = advance(seen, 30);
        assert_eq!(later.remaining, 1970);
        // 领先一个点：每秒 +1，到 200 停住。
        assert_eq!(later.own.conquest, 180);
        assert_eq!(advance(seen, 80).own.conquest, 200);
        assert_eq!(later.enemy.conquest, 0);
        assert_eq!((later.own.destroyed, later.enemy.destroyed), (1375, 200));
        // 推算出来的读数与真实读数一样接得上。
        assert!(follows(&later, &reading(1968, (182, 1500, 5), (0, 200, 4))));
        // 跨过阶段结算：清零后从新阶段继续滑动。
        let next_phase = advance(seen, 205);
        assert_eq!(next_phase.remaining, 1795);
        assert_eq!((next_phase.own.conquest, next_phase.own.destroyed), (5, 0));
        assert_eq!(status(next_phase).phase, 2);
        // 部署阶段计时不走；整场结束后不再往下减。
        assert_eq!(
            advance(reading(2700, (0, 0, 0), (0, 0, 0)), 40).remaining,
            2700
        );
        assert_eq!(advance(reading(3, (0, 0, 1), (0, 0, 0)), 10).remaining, 0);
    }
}
