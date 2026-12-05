//! 己方战机的计时状态：卡组里的每张战机卡，以及每架飞机什么时候能再出动。全部自动，没有手动输入。
//!
//! 三路信息互相印证：
//! - 卡组文件给出每张卡的确切挂载，也就是确切的造价和各种等待时间；
//! - 游戏画面右下角的“在场飞机”小卡给出哪架在场、还剩多少血；
//! - 计分 HUD 上对方击杀值的跳变给出己方有多少造价的单位刚被摧毁。
//!
//! 小卡消失时：前后几秒内对方击杀值正好跳了这架飞机的造价，或者它离场前从没出现过返航箭头，
//! 是被击落；否则是返场，按离场前最后看到的血量套带伤返场的公式。
//! 用一局实战的录像和回放核对：14 次离场全部认对（11 次返场、3 次被击落）。
//!
//! 只做数据处理，不碰窗口和时钟（时刻由调用方给，Unix 毫秒），便于单独测试。

use serde::Serialize;

use super::model::Loadout;

/// 倒计时结束后“就绪”提示保留的时间，之后这条计时被清掉。
pub const READY_LINGER_MS: u64 = 8000;
/// 连续这么多次没看到，才算这架飞机离场了（画面偶尔有一帧认不出）。
const GONE_AFTER: u32 = 3;
/// 一架飞机要连续看到这么多次才算真的在场。机名偶尔会认错成另一张卡，认错只维持一两帧；
/// 实战里没有这一条时，8 个架次被记成了 13 次离场。
const CONFIRM_AFTER: u32 = 4;
/// 返航箭头至少看到这么多次才算数。
const RETURNING_SEEN: u32 = 2;
/// 飞机从画面上消失与对方击杀值跳变，前后相差不超过这么久就算同一件事。
const LOSS_WINDOW_MS: u64 = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// 被击落。
    Destroyed,
    /// 活着返场。弹药打掉多少画面上看不出来，按整套挂载打空算，所以等待时间是上限。
    Returned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timer {
    pub reason: Reason,
    /// 返场时损失的血量百分比；被击落时为 0。
    pub lost_hp: u8,
    pub started_at: u64,
    pub ready_at: u64,
    /// 是否已经用左侧“战机”页签里的 `+1` 饼图进度校准过真实剩余时间。
    pub calibrated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub key: String,
    #[serde(flatten)]
    pub loadout: Loadout,
    /// 卡组里这张卡带了几架。
    pub copies: u32,
    /// 这一刻在场的架数。
    pub airborne: u32,
    pub timers: Vec<Timer>,
}

/// 画面右下角看到的一架在场己方战机。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sighted {
    /// 认出来是卡组里的第几张战机卡；机名没认出来时为 `None`。
    pub card: Option<usize>,
    /// 血量比例（0.0..=1.0）。
    pub hp: f32,
    /// 剩余燃油比例（0.0..=1.0）。
    pub fuel: f32,
    /// 小卡上有返航箭头。
    pub returning: bool,
}

/// 供前端 L1 战场副官消费的在场己方战机实时摘要（仅含己方 HUD 血量/油量/返航状态）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AirborneUnit {
    pub card_key: String,
    pub unit_id: i64,
    pub name: String,
    pub hp_pct: u8,
    pub fuel_pct: u8,
    pub returning: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Flight {
    card: usize,
    hp: f32,
    fuel: f32,
    /// 最近一帧是否显示返航箭头。
    returning_now: bool,
    /// 连续看到的次数。
    seen: u32,
    /// 其中带返航箭头的次数。
    returning: u32,
    misses: u32,
    first_at: u64,
}

/// 一架飞机离场时记下的内容，写诊断日志用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Departure {
    pub card: usize,
    pub reason: Reason,
    pub lost_hp: u8,
    /// 在场了多久。
    pub airborne_ms: u64,
    /// 离场前小卡上出现过返航箭头。
    pub was_returning: bool,
}

#[derive(Debug, Default)]
pub struct Tracker {
    match_key: String,
    own: Vec<Card>,
    flights: Vec<Flight>,
    /// 对方击杀值最近的跳变（数值、时刻）：等着看是不是哪架在场的己方战机没了。
    losses: Vec<(i32, u64)>,
    /// 刚按“返场”记下的计时（第几张卡、起始时刻）：几秒内对方击杀值跳了同样的造价，就改成被击落。
    tentative: Vec<(usize, u64)>,
}

fn delay(loadout: &Loadout, reason: Reason, lost_hp: u8) -> u64 {
    let secs = match reason {
        Reason::Destroyed => loadout.destroyed,
        Reason::Returned => loadout.returned(f64::from(lost_hp) / 100.0, true),
    };
    secs.max(0) as u64 * 1000
}

impl Card {
    /// 记一架离场。已经有 `copies` 架在等时，新的一条顶掉最早就绪的那条（它已经回来又出动了）。
    fn start(&mut self, reason: Reason, lost_hp: u8, now: u64) {
        self.timers.retain(|t| t.ready_at > now);
        if self.timers.len() >= self.copies.max(1) as usize
            && let Some(earliest) = self
                .timers
                .iter()
                .enumerate()
                .min_by_key(|(_, t)| t.ready_at)
                .map(|(i, _)| i)
        {
            self.timers.remove(earliest);
        }
        self.timers.push(Timer {
            reason,
            lost_hp,
            started_at: now,
            ready_at: now + delay(&self.loadout, reason, lost_hp),
            calibrated: reason == Reason::Destroyed,
        });
    }
}

impl Tracker {
    /// 换了一场比赛：计时全部清空。
    pub fn begin_match(&mut self, key: &str) -> bool {
        if self.match_key == key {
            return false;
        }
        self.match_key = key.to_owned();
        for card in &mut self.own {
            card.timers.clear();
            card.airborne = 0;
        }
        self.flights.clear();
        self.losses.clear();
        self.tentative.clear();
        true
    }

    /// 己方卡组里的战机卡（卡组文件里的顺序）。卡组没变时保留计时。
    pub fn set_own(&mut self, cards: Vec<(Loadout, u32)>) {
        let same = self.own.len() == cards.len()
            && self
                .own
                .iter()
                .zip(&cards)
                .all(|(card, (loadout, copies))| {
                    card.loadout == *loadout && card.copies == *copies
                });
        if same {
            return;
        }
        self.flights.clear();
        self.tentative.clear();
        self.own = cards
            .into_iter()
            .enumerate()
            .map(|(index, (loadout, copies))| Card {
                key: format!("own:{index}"),
                loadout,
                copies: copies.max(1),
                airborne: 0,
                timers: Vec::new(),
            })
            .collect();
    }

    pub fn cards(&self) -> usize {
        self.own.len()
    }

    pub fn unit_ids(&self) -> Vec<i64> {
        self.own.iter().map(|c| c.loadout.unit_id).collect()
    }

    pub fn calibrate_from_tab(&mut self, tab: &[super::screen::TabCard], now: u64) -> bool {
        if tab.len() != self.own.len() {
            return false;
        }
        let mut changed = false;
        for (card, tab_card) in self.own.iter_mut().zip(tab) {
            if tab_card.hovered {
                continue;
            }
            match tab_card.cooling_pie {
                None => {
                    if card.airborne == 0 && !card.timers.is_empty() {
                        let before = card.timers.len();
                        card.timers
                            .retain(|t| now.saturating_sub(t.started_at) < 5_000);
                        changed |= card.timers.len() != before;
                    }
                }
                Some(progress) if (0.08..=0.92).contains(&progress) => {
                    let Some(timer) = card
                        .timers
                        .iter_mut()
                        .filter(|t| {
                            t.reason == Reason::Returned
                                && t.ready_at > now
                                && now.saturating_sub(t.started_at) >= 6_000
                        })
                        .min_by_key(|t| t.ready_at)
                    else {
                        continue;
                    };
                    let elapsed_secs = now.saturating_sub(timer.started_at) as f64 / 1000.0;
                    let inferred = (elapsed_secs / f64::from(progress)).round() as i64;
                    let lost = f64::from(timer.lost_hp) / 100.0;
                    let min_secs = card.loadout.returned(lost, false);
                    let max_secs = card.loadout.returned(lost, true);
                    let clamped = inferred.clamp(min_secs, max_secs).max(0) as u64;
                    let new_ready = timer.started_at + clamped * 1000;
                    if new_ready.abs_diff(timer.ready_at) >= 3_000 || !timer.calibrated {
                        timer.ready_at = new_ready;
                        timer.calibrated = true;
                        changed = true;
                    }
                }
                Some(_) => {}
            }
        }
        changed
    }

    pub fn observe_air(&mut self, seen: &[Sighted], now: u64) -> Vec<Departure> {
        self.losses
            .retain(|(_, at)| now.saturating_sub(*at) <= LOSS_WINDOW_MS);
        self.tentative
            .retain(|(_, at)| now.saturating_sub(*at) <= LOSS_WINDOW_MS);
        let confirmed_flights = self
            .flights
            .iter()
            .filter(|f| f.seen >= CONFIRM_AFTER)
            .count();
        let unsure = seen.iter().any(|s| s.card.is_none()) && seen.len() >= confirmed_flights;
        let mut gone: Vec<Flight> = Vec::new();
        for card in 0..self.own.len() {
            let mut readings: Vec<(f32, f32, bool)> = seen
                .iter()
                .filter(|s| s.card == Some(card))
                .map(|s| (s.hp, s.fuel, s.returning))
                .collect();
            let mut kept = Vec::new();
            for mut flight in std::mem::take(&mut self.flights) {
                if flight.card != card {
                    kept.push(flight);
                } else if let Some((hp, fuel, returning)) = readings.pop() {
                    flight.hp = hp;
                    flight.fuel = fuel;
                    flight.returning_now = returning;
                    flight.seen += 1;
                    flight.returning += u32::from(returning);
                    flight.misses = 0;
                    kept.push(flight);
                } else if unsure {
                    kept.push(flight);
                } else {
                    flight.misses += 1;
                    if flight.misses < GONE_AFTER {
                        kept.push(flight);
                    } else if flight.seen >= CONFIRM_AFTER {
                        gone.push(flight);
                    }
                }
            }
            kept.extend(readings.into_iter().map(|(hp, fuel, returning)| Flight {
                card,
                hp,
                fuel,
                returning_now: returning,
                seen: 1,
                returning: u32::from(returning),
                misses: 0,
                first_at: now,
            }));
            self.flights = kept;
        }
        let mut departures = Vec::new();
        for flight in gone {
            let Some(card) = self.own.get_mut(flight.card) else {
                continue;
            };
            // 核弹机 CD 为 46 分钟（一局只用一次），保留卡槽对齐但不记录任何冷却计时。
            if card.loadout.nuke {
                continue;
            }
            let cost = card.loadout.cost as i32;
            let scored = self
                .losses
                .iter()
                .position(|(value, _)| *value == cost)
                .or_else(|| {
                    (flight.hp < 0.85).then(|| {
                        self.losses.iter().position(|(value, _)| {
                            *value > cost && (*value - cost) >= 25 && (*value - cost) % 5 == 0
                        })
                    })?
                });
            if let Some(at) = scored {
                self.losses.remove(at);
            }
            let (reason, lost_hp) = if scored.is_some() || flight.returning < RETURNING_SEEN {
                (Reason::Destroyed, 0)
            } else {
                let lost = ((1.0 - flight.hp).clamp(0.0, 1.0) * 100.0).round() as u8;
                (Reason::Returned, if lost <= 2 { 0 } else { lost.min(99) })
            };
            card.start(reason, lost_hp, now);
            if reason == Reason::Returned {
                self.tentative.push((flight.card, now));
            }
            departures.push(Departure {
                card: flight.card,
                reason,
                lost_hp,
                airborne_ms: now.saturating_sub(flight.first_at),
                was_returning: flight.returning >= RETURNING_SEEN,
            });
        }
        for (index, card) in self.own.iter_mut().enumerate() {
            card.airborne = self
                .flights
                .iter()
                .filter(|f| f.card == index && f.seen >= CONFIRM_AFTER)
                .count() as u32;
        }
        departures
    }

    pub fn own_destroyed(&mut self, value: i32, now: u64) -> bool {
        let cost_of = |card: &Card| card.loadout.cost as i32;
        let matched = self
            .tentative
            .iter()
            .position(|(card, started)| {
                now.saturating_sub(*started) <= LOSS_WINDOW_MS
                    && self
                        .own
                        .get(*card)
                        .is_some_and(|c| !c.loadout.nuke && cost_of(c) == value)
            })
            .or_else(|| {
                self.tentative.iter().position(|(card, started)| {
                    now.saturating_sub(*started) <= LOSS_WINDOW_MS
                        && self.own.get(*card).is_some_and(|c| {
                            if c.loadout.nuke {
                                return false;
                            }
                            let cost = cost_of(c);
                            let damaged_return = c.timers.iter().any(|t| {
                                t.reason == Reason::Returned
                                    && t.started_at == *started
                                    && t.lost_hp >= 15
                            });
                            damaged_return
                                && value > cost
                                && (value - cost) >= 25
                                && (value - cost) % 5 == 0
                        })
                })
            });
        if let Some(at) = matched {
            let (index, started) = self.tentative.remove(at);
            if let Some(card) = self.own.get_mut(index) {
                card.timers
                    .retain(|t| !(t.reason == Reason::Returned && t.started_at == started));
                card.start(Reason::Destroyed, 0, started);
            }
            return true;
        }
        if self.flights.iter().any(|f| {
            self.own.get(f.card).is_some_and(|c| {
                if c.loadout.nuke {
                    return false;
                }
                let cost = cost_of(c);
                cost == value
                    || (f.hp < 0.85
                        && value > cost
                        && (value - cost) >= 25
                        && (value - cost) % 5 == 0)
            })
        }) {
            self.losses.push((value, now));
        }
        false
    }

    /// 丢掉早已就绪的计时。有变化时返回 `true`。
    pub fn prune(&mut self, now: u64) -> bool {
        let mut changed = false;
        for card in &mut self.own {
            let before = card.timers.len();
            card.timers.retain(|t| t.ready_at + READY_LINGER_MS > now);
            changed |= card.timers.len() != before;
        }
        changed
    }

    /// 在 `since`（不含）到 `now`（含）之间到点的计时各属于哪张卡：就绪的那一刻提醒一次用。
    pub fn ready_between(&self, since: u64, now: u64) -> Vec<&str> {
        self.own
            .iter()
            .flat_map(|card| {
                card.timers
                    .iter()
                    .filter(move |t| t.ready_at > since && t.ready_at <= now)
                    .map(move |_| card.loadout.name.as_str())
            })
            .collect()
    }

    pub fn view(&self) -> Vec<Card> {
        self.own.clone()
    }

    /// 返回当前已确认在场的己方战机实时血量、油量与返航状态（供 L1 副官保机提醒使用）。
    pub fn airborne_units(&self) -> Vec<AirborneUnit> {
        self.flights
            .iter()
            .filter(|f| f.seen >= CONFIRM_AFTER)
            .filter_map(|f| {
                let card = self.own.get(f.card)?;
                Some(AirborneUnit {
                    card_key: card.key.clone(),
                    unit_id: card.loadout.unit_id,
                    name: card.loadout.name.clone(),
                    hp_pct: (f.hp.clamp(0.0, 1.0) * 100.0).round() as u8,
                    fuel_pct: (f.fuel.clamp(0.0, 1.0) * 100.0).round() as u8,
                    returning: f.returning_now || f.returning >= RETURNING_SEEN,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::air::model;

    const T0: u64 = 1_000_000;
    const TICK: u64 = 500;

    fn plane(unit: i64) -> Loadout {
        model::loadout(unit, &[]).expect("目录里的战机")
    }

    /// 己方：Su-35S 一架、MiG-35 两架。
    fn tracker() -> Tracker {
        let mut tracker = Tracker::default();
        tracker.begin_match("m1");
        tracker.set_own(vec![(plane(169), 1), (plane(309), 2)]);
        tracker
    }

    fn sighted(card: usize, hp: f32) -> Sighted {
        Sighted {
            card: Some(card),
            hp,
            fuel: 1.0,
            returning: true,
        }
    }

    /// 连续看到 `ticks` 次，返回最后一次的时刻。
    fn fly(tracker: &mut Tracker, seen: &[Sighted], from: u64, ticks: u64) -> u64 {
        for step in 0..ticks {
            assert!(tracker.observe_air(seen, from + step * TICK).is_empty());
        }
        from + (ticks - 1) * TICK
    }

    /// 连续看不到，直到记下离场；返回离场记录和那一刻。
    fn vanish(tracker: &mut Tracker, still: &[Sighted], from: u64) -> (Vec<Departure>, u64) {
        for step in 1..=u64::from(GONE_AFTER) {
            let now = from + step * TICK;
            let left = tracker.observe_air(still, now);
            if !left.is_empty() {
                return (left, now);
            }
        }
        (Vec::new(), from + u64::from(GONE_AFTER) * TICK)
    }

    #[test]
    fn a_plane_that_leaves_the_screen_damaged_gets_the_damaged_return_delay() {
        let mut tracker = tracker();
        let su = plane(169);
        let last = fly(&mut tracker, &[sighted(0, 1.0)], T0, 6);
        assert_eq!(tracker.view()[0].airborne, 1);
        let last = fly(&mut tracker, &[sighted(0, 0.66)], last + TICK, 2);
        // 有一帧机名没认出来：不算离场。
        let unknown = Sighted {
            card: None,
            hp: 0.66,
            fuel: 0.8,
            returning: false,
        };
        assert!(tracker.observe_air(&[unknown], last + TICK).is_empty());
        let (left, at) = vanish(&mut tracker, &[], last + TICK);
        assert_eq!(left.len(), 1);
        assert_eq!(
            (left[0].card, left[0].reason, left[0].lost_hp),
            (0, Reason::Returned, 34)
        );
        let timer = tracker.view()[0].timers[0].clone();
        // 弹药耗尽 + 0.5 × 造价 × 损失比例
        let expected = su.out_of_ammo + (0.5 * su.cost as f64 * 0.34).floor() as i64;
        assert_eq!(timer.ready_at, at + expected as u64 * 1000);
        assert_eq!(tracker.view()[0].airborne, 0);
    }

    #[test]
    fn a_plane_that_vanishes_as_the_enemy_scores_its_cost_was_shot_down() {
        let su = plane(169);
        // 击杀值先跳、飞机后消失。
        let mut tracker = tracker();
        let last = fly(&mut tracker, &[sighted(0, 0.4)], T0, 5);
        assert!(!tracker.own_destroyed(su.cost as i32, last));
        let (left, _) = vanish(&mut tracker, &[], last);
        assert_eq!(left[0].reason, Reason::Destroyed);
        assert_eq!(tracker.view()[0].timers[0].reason, Reason::Destroyed);
        // 飞机先消失（先按返场记）、击杀值后跳：改成被击落，从消失那一刻算起。
        let mut tracker = self::tracker();
        let last = fly(&mut tracker, &[sighted(0, 0.4)], T0, 5);
        let (left, at) = vanish(&mut tracker, &[], last);
        assert_eq!(left[0].reason, Reason::Returned);
        assert!(tracker.own_destroyed(su.cost as i32, at + 1000));
        let timers = tracker.view()[0].timers.clone();
        assert_eq!(timers.len(), 1);
        assert_eq!(
            (timers[0].reason, timers[0].started_at),
            (Reason::Destroyed, at)
        );
        assert_eq!(timers[0].ready_at, at + su.destroyed as u64 * 1000);
        // 没有自己的同价位战机在场时，队友的损失与这里无关。
        assert!(!tracker.own_destroyed(su.cost as i32, at + 60_000));
        assert_eq!(tracker.view()[0].timers.len(), 1);
    }

    #[test]
    fn a_plane_that_vanishes_without_ever_turning_home_was_shot_down() {
        let mut tracker = tracker();
        let su = plane(169);
        let fighting = Sighted {
            card: Some(0),
            hp: 0.8,
            fuel: 0.5,
            returning: false,
        };
        let last = fly(&mut tracker, &[fighting], T0, 6);
        // 对方击杀值没有单独跳出它的造价（和别的损失并在了一起），但它没返航就消失了。
        let (left, at) = vanish(&mut tracker, &[], last);
        assert_eq!(
            (left[0].reason, left[0].was_returning),
            (Reason::Destroyed, false)
        );
        assert_eq!(
            tracker.view()[0].timers[0].ready_at,
            at + su.destroyed as u64 * 1000
        );
    }

    #[test]
    fn a_name_misread_for_a_frame_or_two_does_not_create_a_sortie() {
        let mut tracker = tracker();
        // MiG-35 在场，其中两帧被认成了 Su-35S。
        let last = fly(&mut tracker, &[sighted(1, 1.0)], T0, 6);
        tracker.observe_air(&[sighted(0, 1.0)], last + TICK);
        tracker.observe_air(&[sighted(0, 1.0)], last + 2 * TICK);
        let last = fly(&mut tracker, &[sighted(1, 1.0)], last + 3 * TICK, 8);
        let view = tracker.view();
        assert!(view[0].timers.is_empty(), "认错的 Su-35S 不应该有计时");
        assert!(view[1].timers.is_empty(), "MiG-35 一直在场");
        assert_eq!((view[0].airborne, view[1].airborne), (0, 1));
        // 它真正离场时只记一次。
        let (left, _) = vanish(&mut tracker, &[], last);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].card, 1);
    }

    #[test]
    fn two_planes_of_one_card_are_tracked_separately() {
        let mut tracker = tracker();
        let last = fly(&mut tracker, &[sighted(1, 1.0), sighted(1, 0.5)], T0, 5);
        assert_eq!(tracker.view()[1].airborne, 2);
        // 一架离场，另一架还在。
        let (left, at) = vanish(&mut tracker, &[sighted(1, 1.0)], last);
        assert_eq!(left.len(), 1);
        assert_eq!(tracker.view()[1].timers.len(), 1);
        let (left, _) = vanish(&mut tracker, &[], at);
        assert_eq!(left.len(), 1);
        assert_eq!(tracker.view()[1].timers.len(), 2);
    }

    #[test]
    fn a_new_match_clears_the_timers_but_keeps_the_deck() {
        let mut tracker = tracker();
        let last = fly(&mut tracker, &[sighted(0, 1.0)], T0, 5);
        vanish(&mut tracker, &[], last);
        assert_eq!(tracker.view()[0].timers.len(), 1);
        assert!(!tracker.begin_match("m1"));
        assert!(tracker.begin_match("m2"));
        let view = tracker.view();
        assert_eq!(view.len(), 2);
        assert!(view.iter().all(|c| c.timers.is_empty() && c.airborne == 0));
    }

    #[test]
    fn finished_timers_linger_briefly_then_go() {
        let mut tracker = tracker();
        let last = fly(&mut tracker, &[sighted(0, 1.0)], T0, 5);
        let (_, at) = vanish(&mut tracker, &[], last);
        let done = at + plane(169).out_of_ammo as u64 * 1000;
        // 到点的那一刻报一次，之前之后都不报。
        assert!(tracker.ready_between(at, done - 1).is_empty());
        assert_eq!(tracker.ready_between(done - 1, done), ["Su-35S"]);
        assert!(tracker.ready_between(done, done + 1000).is_empty());
        assert!(!tracker.prune(done + READY_LINGER_MS - 1));
        assert!(tracker.prune(done + READY_LINGER_MS));
        assert!(tracker.view()[0].timers.is_empty());
    }

    #[test]
    fn fighter_tab_pie_calibrates_partial_ammo_and_clears_early_ready() {
        use crate::air::screen::TabCard;
        let mut tracker = tracker();
        let su = plane(169);
        let last = fly(&mut tracker, &[sighted(0, 1.0)], T0, 5);
        let (_, at) = vanish(&mut tracker, &[], last);
        assert!(!tracker.view()[0].timers[0].calibrated);
        assert_eq!(
            tracker.view()[0].timers[0].ready_at,
            at + su.out_of_ammo as u64 * 1000
        );
        let tab = vec![
            TabCard {
                name: None,
                hovered: false,
                cooling_pie: Some(0.5),
            },
            TabCard {
                name: None,
                hovered: false,
                cooling_pie: None,
            },
        ];
        assert!(tracker.calibrate_from_tab(&tab, at + 60_000));
        assert!(tracker.view()[0].timers[0].calibrated);
        assert_eq!(tracker.view()[0].timers[0].ready_at, at + 120_000);
        let ready_tab = vec![
            TabCard {
                name: None,
                hovered: false,
                cooling_pie: None,
            },
            TabCard {
                name: None,
                hovered: false,
                cooling_pie: None,
            },
        ];
        assert!(tracker.calibrate_from_tab(&ready_tab, at + 65_000));
        assert!(tracker.view()[0].timers.is_empty());
    }

    #[test]
    fn mixed_death_jump_converts_damaged_return_to_destroyed() {
        let mut tracker = tracker();
        let su = plane(169);
        let last = fly(&mut tracker, &[sighted(0, 0.5)], T0, 5);
        let (left, at) = vanish(&mut tracker, &[], last);
        assert_eq!(left[0].reason, Reason::Returned);
        assert!(tracker.own_destroyed(su.cost as i32 + 90, at + 1000));
        assert_eq!(tracker.view()[0].timers[0].reason, Reason::Destroyed);
        assert_eq!(
            tracker.view()[0].timers[0].ready_at,
            at + su.destroyed as u64 * 1000
        );
    }

    #[test]
    fn nuclear_own_aircraft_never_records_cd_timer() {
        let mut tracker = Tracker::default();
        tracker.begin_match("m-nuke");
        let b2_nuke = model::loadout(299, &[1083]).expect("B-2 Nuke");
        assert!(b2_nuke.nuke);
        tracker.set_own(vec![(b2_nuke, 1), (plane(169), 1)]);
        let last = fly(&mut tracker, &[sighted(0, 1.0)], T0, 5);
        let (left, _) = vanish(&mut tracker, &[], last);
        assert!(left.is_empty());
        assert!(tracker.view()[0].timers.is_empty());
        // 核机仍保留在 own 列表里，避免破坏左侧战机页下标对齐。
        assert_eq!(tracker.cards(), 2);
    }

    #[test]
    fn airborne_units_expose_live_fuel_and_returning_state() {
        let mut tracker = tracker();
        let low_fuel = Sighted {
            card: Some(0),
            hp: 0.9,
            fuel: 0.18,
            returning: false,
        };
        let last = fly(&mut tracker, &[low_fuel], T0, 5);
        let units = tracker.airborne_units();
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].name, "Su-35S");
        assert_eq!(units[0].hp_pct, 90);
        assert_eq!(units[0].fuel_pct, 18);
        assert!(!units[0].returning);

        // 下令返航后 returning 立刻置 true
        let rtbing = Sighted {
            card: Some(0),
            hp: 0.9,
            fuel: 0.16,
            returning: true,
        };
        fly(&mut tracker, &[rtbing], last + TICK, 1);
        let units = tracker.airborne_units();
        assert!(units[0].returning);
        assert_eq!(units[0].fuel_pct, 16);
    }
}
