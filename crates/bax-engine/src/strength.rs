//! 实力评级：0–100 分与 ABCD± 等级，另给出打法类型和新号提示。
//!
//! 三层数据，全部来自本地已归档的资料，开局前就能算：
//!
//! 1. 生涯统计（每小时击毁、击毁/损失比、胜率、排位场数）作起点，相当于先垫 [`PRIOR_MATCHES`] 场；
//! 2. 最近的有效排位 5v5 战报里，相对同场十人的表现；名单上和查询过的玩家再加上比赛摘要里的同一项；
//! 3. 战报里的出兵构成，用来判定打法并抵消支援打法天然的数据优势。
//!
//! 评级不使用 ELO：它回答“在自己那一档的对局里打得怎么样”，与名单上的 ELO 并排阅读。
//! 系数取自 2026-12 对约 1200 名活跃玩家、1.5 万场排位的离线研究，50 分是活跃玩家的中位水平。
//! 公式、等级和取值依据见 `docs/reference/strength-rating.md`。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use bax_batrace::model::{
    MatchInfo, MatchReportResponse, MatchSummary, PlayerInfoResponse, PlayerMatchesResponse,
    PlayerStats,
};
use bax_batrace::{ApiError, BatraceClient};
use bax_core::report::UnitKind;
use bax_core::{MatchId, PlayerId, Team, Timestamp};
use bax_store::{Store, StoreError};
use serde::Serialize;

/// 每名玩家最多使用的最近有效战报数。
const MAX_MATCHES: usize = 60;
/// 生涯起点折合的场数。
const PRIOR_MATCHES: f64 = 8.0;
/// 没有生涯统计时，至少要有这么多场有效战报才给出评级。
const MIN_MATCHES_WITHOUT_CAREER: usize = 3;
/// 判定打法至少需要的带出兵数据的战报数。
const MIN_STYLE_MATCHES: usize = 3;
/// 短于这个时长的对局不计（提前结束的对局数据没有可比性）。
const MIN_DURATION_SECS: i64 = 600;
/// 支援投入占比每高出基准 1，表现分天然高出这么多。
const STYLE_SLOPE: f64 = 0.40;
const STYLE_BASELINE: f64 = 0.45;
/// 单场表现分的缩放与截断。
const MATCH_SCALE: f64 = 0.542;
const MATCH_CLIP: f64 = 0.6;
/// 单场缓存的上限，超过后整体清空。
const CACHE_LIMIT: usize = 8192;
/// 留着比赛摘要的玩家数上限，超过后整体清空。
const FEED_LIMIT: usize = 512;
/// 每名玩家的有效排位目标；本地战报和比赛摘要按比赛 ID 合计。
pub(crate) const WANTED_MATCHES: usize = 20;
/// 比赛摘要接口一页至多给这么多场。
const FEED_PAGE: u32 = 50;
/// 接口只列最近 100 场，所以至多两页。
const FEED_PAGES: u32 = 2;
/// 同一名玩家两页之间的间隔。
const FEED_PAUSE: std::time::Duration = std::time::Duration::from_millis(450);

/// 打法类型，按出兵价值里支援类单位的占比划分。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum PlayStyle {
    /// 侦察、步兵、战车、运输直升机为主。
    Frontline,
    Mixed,
    /// 后勤、防空、火炮、攻击直升机、固定翼、无人机为主。
    Support,
}

/// 一名玩家的实力评级。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StrengthRating {
    /// 0–100，保留一位小数。40 及格，50 是活跃玩家的中位水平。
    pub score: f64,
    /// `A+` … `D-`。
    pub grade: String,
    /// 带出兵数据的战报不足时为 `None`。
    pub style: Option<PlayStyle>,
    /// 用到的有效排位场数：本地战报加比赛摘要。
    pub matches: u32,
    /// 其中只有比赛摘要、没有完整战报的场数。
    pub summaries: u32,
    /// 是否用上了生涯统计。
    pub career: bool,
    /// 排位场数很少，生涯数据却达到老玩家前列。
    pub smurf: bool,
}

/// 一场比赛里每名玩家的表现分与支援投入占比。比赛不合用时整场为空。
#[derive(Debug, Default)]
struct MatchScore {
    players: BTreeMap<PlayerId, (f64, Option<f64>)>,
}

/// 一名玩家从比赛摘要得到的逐场表现分，新的在前。
type Feed = Arc<Vec<(MatchId, f64)>>;

/// 单场结果的缓存。战报入库后不再变化，同一场比赛只解析一次。
#[derive(Debug, Default)]
pub(crate) struct Cache {
    matches: Mutex<HashMap<MatchId, Arc<MatchScore>>>,
    /// 取回的比赛摘要：取回的时刻，和这名玩家的逐场表现分（新的在前）。只留在内存里，重启后重新取。
    feeds: Mutex<HashMap<PlayerId, (Timestamp, Feed)>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Career {
    games: f64,
    win_rate: f64,
    /// 击毁单位数 ÷ 损失单位数。
    kill_loss: f64,
    kills_per_hour: f64,
}

struct LocalSample {
    id: MatchId,
    performance: f64,
    share: Option<f64>,
}

fn local_samples(
    store: &Store,
    cache: &Cache,
    player: PlayerId,
    limit: usize,
    catalog: &mut Option<HashMap<i64, UnitKind>>,
) -> Result<Vec<LocalSample>, StoreError> {
    let mut samples = Vec::new();
    for id in store.rated_player_report_ids(player)? {
        let score = match cache.get(id) {
            Some(score) => score,
            None => {
                if catalog.is_none() {
                    *catalog = Some(crate::postmatch::cached_catalog(store)?);
                }
                let kinds = catalog.as_ref().expect("目录已读取");
                let score = Arc::new(
                    store
                        .report(id)?
                        .and_then(|raw| serde_json::from_str::<MatchReportResponse>(&raw.raw).ok())
                        .and_then(|response| response.match_info)
                        .map(|info| match_score(&info, kinds))
                        .unwrap_or_default(),
                );
                // 目录还没取到时算不出打法，等目录到了重算。
                if !kinds.is_empty() {
                    cache.put(id, Arc::clone(&score));
                }
                score
            }
        };
        if let Some(&(performance, share)) = score.players.get(&player) {
            samples.push(LocalSample {
                id,
                performance,
                share,
            });
            if samples.len() == limit {
                break;
            }
        }
    }
    Ok(samples)
}

pub(crate) fn local_sample_ids(
    store: &Store,
    cache: &Cache,
    player: PlayerId,
) -> Result<HashSet<MatchId>, StoreError> {
    Ok(
        local_samples(store, cache, player, WANTED_MATCHES, &mut None)?
            .into_iter()
            .map(|sample| sample.id)
            .collect(),
    )
}

pub(crate) fn ratings(
    store: &Store,
    cache: &Cache,
    players: Vec<PlayerId>,
) -> Result<BTreeMap<PlayerId, StrengthRating>, StoreError> {
    let mut catalog: Option<HashMap<i64, UnitKind>> = None;
    let mut out = BTreeMap::new();
    let records = store.players(&players)?;
    for player in players {
        let career = records
            .iter()
            .find(|r| r.id == player)
            .and_then(|r| r.profile_json.as_deref())
            .and_then(|raw| serde_json::from_str::<PlayerInfoResponse>(raw).ok())
            .and_then(|profile| profile.stat_info)
            .and_then(|stats| career(&stats));
        let local = local_samples(store, cache, player, MAX_MATCHES, &mut catalog)?;
        let mut performances: Vec<_> = local.iter().map(|sample| sample.performance).collect();
        let shares: Vec<_> = local.iter().filter_map(|sample| sample.share).collect();
        // 本地没有完整战报的场次用比赛摘要补上。
        let mut summaries = 0;
        if let Some(feed) = cache.feed(player) {
            let stored: HashSet<_> = local.iter().map(|sample| sample.id).collect();
            for (id, performance) in feed.iter() {
                if performances.len() >= MAX_MATCHES {
                    break;
                }
                if !stored.contains(id) {
                    performances.push(*performance);
                    summaries += 1;
                }
            }
        }
        if let Some(mut rating) = combine(career, &performances, &shares) {
            rating.summaries = summaries;
            out.insert(player, rating);
        }
    }
    Ok(out)
}

impl Cache {
    fn get(&self, id: MatchId) -> Option<Arc<MatchScore>> {
        self.matches.lock().ok()?.get(&id).cloned()
    }

    fn put(&self, id: MatchId, score: Arc<MatchScore>) {
        if let Ok(mut map) = self.matches.lock() {
            if map.len() >= CACHE_LIMIT {
                map.clear();
            }
            map.insert(id, score);
        }
    }

    fn feed(&self, player: PlayerId) -> Option<Feed> {
        self.feeds
            .lock()
            .ok()?
            .get(&player)
            .map(|(_, feed)| Arc::clone(feed))
    }

    /// 这名玩家的摘要是什么时候取回的。
    pub(crate) fn feed_fetched_at(&self, player: PlayerId) -> Option<Timestamp> {
        self.feeds.lock().ok()?.get(&player).map(|(at, _)| *at)
    }

    pub(crate) fn set_feed(&self, player: PlayerId, feed: Vec<(MatchId, f64)>, at: Timestamp) {
        if let Ok(mut map) = self.feeds.lock() {
            if map.len() >= FEED_LIMIT {
                map.clear();
            }
            map.insert(player, (at, Arc::new(feed)));
        }
    }
}

/// 生涯统计不完整（没有场数、没有胜负、时长不足半小时）时不作起点。
fn career(stats: &PlayerStats) -> Option<Career> {
    let games = stats.fights_count_rt.filter(|n| *n > 0)?;
    // 官方统计会省略零值。
    let wins = stats.win_count_rt.unwrap_or(0);
    let losses = stats.loss_count_rt.unwrap_or(0);
    let kills = stats.units_killed_count_rt?;
    let lost = stats.units_lost_count_rt.unwrap_or(0);
    let secs = stats.match_duration_time_sec_rt.filter(|s| *s >= 1800)?;
    (wins + losses > 0 && kills >= 0).then(|| Career {
        games: games as f64,
        win_rate: wins as f64 / (wins + losses) as f64,
        kill_loss: kills as f64 / lost.max(1) as f64,
        kills_per_hour: kills as f64 / (secs as f64 / 3600.0),
    })
}

impl Career {
    /// 生涯数据对应的表现分起点。各项先截到合理范围，极端值不会把起点带偏。
    fn prior(&self) -> f64 {
        -0.73
            + 0.14 * self.kills_per_hour.clamp(40.0, 95.0).ln()
            + 0.23 * self.kill_loss.clamp(0.5, 2.5).ln()
            + 0.09 * self.win_rate.clamp(0.30, 0.85)
            + 0.015 * self.games.max(1.0).ln()
    }

    /// 排位不足 150 场，而胜率、每小时击毁、击毁/损失比里至少两项达到老玩家的前一成。
    fn smurf(&self) -> bool {
        let strong = [
            self.win_rate >= 0.68,
            self.kills_per_hour >= 74.0,
            self.kill_loss >= 1.35,
        ];
        (10.0..150.0).contains(&self.games) && strong.iter().filter(|hit| **hit).count() >= 2
    }
}

/// 一场有效排位 5v5 里十名玩家各自的表现分和支援投入占比。
fn match_score(info: &MatchInfo, catalog: &HashMap<i64, UnitKind>) -> MatchScore {
    let duration = info.total_play_time_in_sec.or_else(|| {
        info.end_time
            .zip(info.start_time)
            .map(|(end, start)| end - start)
    });
    let roster: Vec<_> = info.players().collect();
    if info.data.len() != 10 || duration.is_none_or(|secs| secs < MIN_DURATION_SECS) {
        return MatchScore::default();
    }
    let rows: Vec<_> = roster
        .iter()
        .map(|(_, p)| {
            (
                p.team(),
                amount(p.destruction_score),
                amount(p.losses_score),
                amount(p.objectives_captured),
            )
        })
        .collect();
    let Some(scores) = performances(&rows) else {
        return MatchScore::default();
    };
    let players = roster
        .iter()
        .zip(scores)
        .map(|((id, player), performance)| (*id, (performance, support_share(player, catalog))))
        .collect();
    MatchScore { players }
}

/// 取一名玩家的比赛摘要，算出逐场表现分（新的在前）。
///
/// 接口一页至多 50 场，只列最近 100 场。与本地有效场次去重后仍不足 [`WANTED_MATCHES`] 场才翻页。
/// 第一页失败算失败；后面的页失败时保留已经取到的，并把错误一并交回。
pub(crate) async fn fetch_feed(
    client: &BatraceClient,
    player: PlayerId,
    local_ids: &HashSet<MatchId>,
) -> Result<(Vec<(MatchId, f64)>, Option<ApiError>), ApiError> {
    let mut feed = Vec::new();
    let mut seen = HashSet::new();
    let mut offset = 0u32;
    for page in 0..FEED_PAGES {
        if page > 0 {
            tokio::time::sleep(FEED_PAUSE).await;
        }
        let fetched = match client.player_matches(player, offset, FEED_PAGE).await {
            Ok(fetched) => fetched.data,
            Err(error) if page == 0 => return Err(error),
            Err(error) => return Ok((feed, Some(error))),
        };
        let listed = u32::try_from(fetched.matches.len()).unwrap_or(u32::MAX);
        feed.extend(
            feed_performances(player, &fetched)
                .into_iter()
                .filter(|(id, _)| seen.insert(*id)),
        );
        offset = offset.saturating_add(listed);
        let enough = local_ids.union(&seen).count() >= WANTED_MATCHES;
        let last_page = fetched
            .total_count
            .map_or(listed < FEED_PAGE, |total| i64::from(offset) >= total);
        if enough || listed == 0 || last_page {
            break;
        }
    }
    Ok((feed, None))
}

/// 比赛摘要里这名玩家的逐场表现分，顺序同摘要（新的在前）。
///
/// 摘要与完整战报用同一套算法，只是没有单位数据，判不了打法。
/// 只取十名真人、5v5、不少于 10 分钟、人人有赛前 ELO 的排位。
pub(crate) fn feed_performances(
    player: PlayerId,
    feed: &PlayerMatchesResponse,
) -> Vec<(MatchId, f64)> {
    feed.matches
        .iter()
        .filter_map(|entry| {
            let performance = summary_performance(player, entry.data.as_ref()?)?;
            Some((entry.id()?, performance))
        })
        .collect()
}

fn summary_performance(player: PlayerId, summary: &MatchSummary) -> Option<f64> {
    let roster: Vec<_> = summary.players().collect();
    if summary.match_type.unwrap_or(0) != 0
        || summary.data.len() != 10
        || summary
            .total_play_time_in_sec
            .is_none_or(|secs| secs < MIN_DURATION_SECS)
        || roster.iter().any(|(_, p)| p.old_rating.is_none())
    {
        return None;
    }
    let rows: Vec<_> = roster
        .iter()
        .map(|(_, p)| {
            (
                p.team(),
                amount(p.destruction_score),
                amount(p.losses_score),
                amount(p.objectives_captured),
            )
        })
        .collect();
    let scores = performances(&rows)?;
    roster
        .iter()
        .zip(scores)
        .find(|((id, _), _)| *id == player)
        .map(|(_, score)| score)
}

fn amount(value: Option<i64>) -> f64 {
    value.unwrap_or(0).max(0) as f64
}

/// 十名玩家各自的（队伍、击毁分、损失分、占点数）换成表现分。不是 5v5 时为 `None`。
fn performances(rows: &[(Option<Team>, f64, f64, f64)]) -> Option<Vec<f64>> {
    let on = |team| rows.iter().filter(|row| row.0 == Some(team)).count();
    if rows.len() != 10 || on(Team::Alpha) != 5 || on(Team::Bravo) != 5 {
        return None;
    }
    let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let kills: Vec<f64> = rows.iter().map(|row| row.1).collect();
    let losses: Vec<f64> = rows.iter().map(|row| row.2).collect();
    let objectives: Vec<f64> = rows.iter().map(|row| row.3).collect();
    // 全场的交战规模：十人击毁分与损失分的均值。
    let scale = ((mean(&kills) + mean(&losses)) / 2.0).max(300.0);
    let objective_scale = mean(&objectives).max(0.2);
    let raw: Vec<f64> = rows
        .iter()
        .map(|row| row.1 / scale - 0.6 * row.2 / scale + 0.03 * row.3 / objective_scale)
        .collect();
    let lobby = mean(&raw);
    let team_mean = |team| {
        let values: Vec<f64> = rows
            .iter()
            .zip(&raw)
            .filter(|(row, _)| row.0 == Some(team))
            .map(|(_, x)| *x)
            .collect();
        mean(&values)
    };
    let (alpha, bravo) = (team_mean(Team::Alpha), team_mean(Team::Bravo));
    Some(
        rows.iter()
            .zip(&raw)
            .map(|(row, x)| {
                let team = if row.0 == Some(Team::Alpha) {
                    alpha
                } else {
                    bravo
                };
                // 队伍赢了全队数据都好看：自己的分只减去半个本队平均，另一半按全场平均扣。
                (MATCH_SCALE * (x - 0.5 * team - 0.5 * lobby)).clamp(-MATCH_CLIP, MATCH_CLIP)
            })
            .collect(),
    )
}

/// 出兵价值里支援类单位的占比。目录里查不到的单位和非作战单位不计；没有可归类的出兵时为 `None`。
fn support_share(
    player: &bax_batrace::model::MatchPlayer,
    catalog: &HashMap<i64, UnitKind>,
) -> Option<f64> {
    let (mut support, mut frontline) = (0.0, 0.0);
    for unit in player.unit_data.values() {
        let Some(kind) = unit.id.and_then(|id| catalog.get(&id)) else {
            continue;
        };
        let cost = unit.cost.or(kind.base_cost).unwrap_or(0).max(0) as f64;
        match (kind.category, kind.role) {
            // 无人机、后勤、防空、火炮、攻击直升机、固定翼。
            (Some(0), Some(100)) | (Some(3 | 6), _) => support += cost,
            (Some(5), role) if !matches!(role, Some(71 | 72)) => support += cost,
            // 侦察、步兵、战车、运输直升机。
            (Some(0 | 1 | 2 | 5), _) => frontline += cost,
            _ => {}
        }
    }
    (support + frontline > 0.0).then(|| support / (support + frontline))
}

fn combine(career: Option<Career>, performances: &[f64], shares: &[f64]) -> Option<StrengthRating> {
    if career.is_none() && performances.len() < MIN_MATCHES_WITHOUT_CAREER {
        return None;
    }
    let prior = career.map_or(0.0, |c| c.prior());
    let n = performances.len() as f64;
    let mut value =
        (performances.iter().sum::<f64>() + PRIOR_MATCHES * prior) / (n + PRIOR_MATCHES);
    let mut style = None;
    if !shares.is_empty() {
        let r = shares.len() as f64;
        let share = shares.iter().sum::<f64>() / r;
        // 战报少时占比不稳，修正量按 r/(r+2) 收缩。
        value -= STYLE_SLOPE * (r / (r + 2.0)) * (share - STYLE_BASELINE);
        if shares.len() >= MIN_STYLE_MATCHES {
            style = Some(if share < 0.40 {
                PlayStyle::Frontline
            } else if share > 0.50 {
                PlayStyle::Support
            } else {
                PlayStyle::Mixed
            });
        }
    }
    let score = ((50.0 + 200.0 * value).clamp(0.0, 100.0) * 10.0).round() / 10.0;
    Some(StrengthRating {
        score,
        grade: grade(score).to_owned(),
        style,
        matches: performances.len() as u32,
        summaries: 0,
        career: career.is_some(),
        smurf: career.is_some_and(|c| c.smurf()),
    })
}

fn grade(score: f64) -> &'static str {
    const STEPS: [(f64, &str); 11] = [
        (85.0, "A+"),
        (77.0, "A"),
        (70.0, "A-"),
        (65.0, "B+"),
        (60.0, "B"),
        (55.0, "B-"),
        (50.0, "C+"),
        (45.0, "C"),
        (40.0, "C-"),
        (30.0, "D+"),
        (20.0, "D"),
    ];
    STEPS
        .iter()
        .find(|(floor, _)| score >= *floor)
        .map_or("D-", |(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bax_batrace::model::{MatchListEntry, MatchPlayer, MatchSummaryPlayer, UnitInstance};

    fn veteran() -> Career {
        Career {
            games: 426.0,
            win_rate: 0.536,
            kill_loss: 1.048,
            kills_per_hour: 65.2,
        }
    }

    /// Alpha 是 0–4，Bravo 是 5–9；每人 (击毁分, 损失分, 占点)。
    fn report(players: [(i64, i64, i64); 10]) -> MatchInfo {
        let mut info = MatchInfo {
            total_play_time_in_sec: Some(1800),
            ..Default::default()
        };
        for (id, (kills, losses, objectives)) in players.into_iter().enumerate() {
            info.data.insert(
                (900_100 + id).to_string(),
                MatchPlayer {
                    team_id: (id >= 5).then_some(1),
                    destruction_score: Some(kills),
                    losses_score: Some(losses),
                    objectives_captured: Some(objectives),
                    ..Default::default()
                },
            );
        }
        info
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn a_median_player_scores_about_fifty_and_grades_follow_the_table() {
        let rating = combine(Some(veteran()), &[], &[]).expect("有生涯统计就有评级");
        assert!((rating.score - 50.9).abs() < 0.11, "{}", rating.score);
        assert_eq!(rating.grade, "C+");
        assert_eq!(
            (rating.matches, rating.career, rating.style),
            (0, true, None)
        );
        for (score, name) in [
            (100.0, "A+"),
            (85.0, "A+"),
            (84.9, "A"),
            (70.0, "A-"),
            (69.9, "B+"),
            (55.0, "B-"),
            (40.0, "C-"),
            (39.9, "D+"),
            (20.0, "D"),
            (19.9, "D-"),
        ] {
            assert_eq!(grade(score), name, "{score}");
        }
    }

    #[test]
    fn matches_pull_the_career_start_and_few_matches_need_a_career() {
        assert!(combine(None, &[0.3, 0.3], &[]).is_none());
        let rating = combine(None, &[0.3, 0.3, 0.3], &[]).expect("三场起评");
        // (0.9 + 8 × 0) / 11
        assert!((rating.score - (50.0 + 200.0 * 0.9 / 11.0)).abs() < 0.06);
        assert!(!rating.career && !rating.smurf);
        let start = combine(Some(veteran()), &[], &[]).expect("评级").score;
        let better = combine(Some(veteran()), &[0.2; 8], &[])
            .expect("评级")
            .score;
        assert!((better - start - 200.0 * (0.2 - veteran().prior()) / 2.0).abs() < 0.11);
    }

    #[test]
    fn support_play_is_discounted_and_named_after_three_reports() {
        let plain = combine(Some(veteran()), &[0.1; 6], &[]).expect("评级");
        let support = combine(Some(veteran()), &[0.1; 6], &[0.65; 6]).expect("评级");
        let front = combine(Some(veteran()), &[0.1; 6], &[0.25; 6]).expect("评级");
        assert_eq!(support.style, Some(PlayStyle::Support));
        assert_eq!(front.style, Some(PlayStyle::Frontline));
        // 200 × 0.40 × 6/8 × (0.65 − 0.45) = 12 分
        assert!((plain.score - support.score - 12.0).abs() < 0.11);
        assert!((front.score - plain.score - 12.0).abs() < 0.11);
        let mixed = combine(Some(veteran()), &[0.1; 6], &[0.45; 3]).expect("评级");
        assert_eq!(mixed.style, Some(PlayStyle::Mixed));
        let unsure = combine(Some(veteran()), &[0.1; 6], &[0.9; 2]).expect("评级");
        assert_eq!(unsure.style, None, "两场不足以判定打法");
    }

    #[test]
    fn new_accounts_with_veteran_numbers_are_flagged() {
        let stats = |games, wins, losses, kills, lost, secs| PlayerStats {
            fights_count_rt: Some(games),
            win_count_rt: Some(wins),
            loss_count_rt: Some(losses),
            units_killed_count_rt: Some(kills),
            units_lost_count_rt: Some(lost),
            match_duration_time_sec_rt: Some(secs),
            ..Default::default()
        };
        // 80 场、胜率 75%、每小时 80 个击毁。
        let strong = career(&stats(80, 60, 20, 3200, 3000, 144_000)).expect("完整");
        assert!(close(strong.win_rate, 0.75) && close(strong.kills_per_hour, 80.0));
        assert!(strong.smurf());
        // 同样的数据放在 400 场的老号上不算。
        assert!(
            !career(&stats(400, 300, 100, 16_000, 15_000, 720_000))
                .expect("完整")
                .smurf()
        );
        // 新号只有一项突出不算。
        assert!(
            !career(&stats(80, 60, 20, 2400, 3000, 144_000))
                .expect("完整")
                .smurf()
        );
        // 没有场数、没有胜负或时长太短时不作起点。
        assert!(career(&PlayerStats::default()).is_none());
        assert!(career(&stats(5, 0, 0, 100, 100, 9000)).is_none());
        assert!(career(&stats(1, 1, 0, 30, 10, 900)).is_none());
    }

    #[test]
    fn match_scores_are_relative_to_the_lobby_and_half_of_the_team() {
        let info = report([
            (6000, 2000, 2),
            (4000, 3000, 1),
            (4000, 3000, 1),
            (3000, 3000, 1),
            (3000, 4000, 0),
            (3000, 4000, 1),
            (3000, 4000, 1),
            (3000, 4000, 1),
            (3000, 4000, 1),
            (3000, 4000, 1),
        ]);
        let score = match_score(&info, &HashMap::new());
        assert_eq!(score.players.len(), 10);
        let of = |id: u64| score.players[&PlayerId(900_100 + id)].0;
        assert!(of(0) > of(1) && of(1) > of(4), "队内按表现排序");
        assert!(close(of(5), of(9)));
        // 全场的表现分合计为零：每人减去半个本队平均和半个全场平均。
        let total: f64 = score.players.values().map(|(x, _)| x).sum();
        assert!(total.abs() < 1e-9);
        // 赢的一方整体更高，但差距只留一半。
        let raw_gap = {
            let scale = 3500.0;
            let x = |k: f64, l: f64, o: f64| k / scale - 0.6 * l / scale + 0.03 * o / 1.0;
            let alpha = (x(6000., 2000., 2.)
                + 2.0 * x(4000., 3000., 1.)
                + x(3000., 3000., 1.)
                + x(3000., 4000., 0.))
                / 5.0;
            alpha - x(3000., 4000., 1.)
        };
        let alpha_mean = (0..5).map(of).sum::<f64>() / 5.0;
        assert!(close(alpha_mean - of(5), MATCH_SCALE * raw_gap * 0.5));
        assert!(score.players.values().all(|(_, share)| share.is_none()));
    }

    #[test]
    fn short_or_irregular_matches_are_ignored() {
        let regular = [(3000, 3000, 1); 10];
        let mut short = report(regular);
        short.total_play_time_in_sec = Some(599);
        assert!(match_score(&short, &HashMap::new()).players.is_empty());
        let mut uneven = report(regular);
        uneven.data.get_mut("900104").expect("玩家").team_id = Some(1);
        assert!(match_score(&uneven, &HashMap::new()).players.is_empty());
        let mut with_ai = report(regular);
        let ai = with_ai.data.remove("900109").expect("玩家");
        with_ai
            .data
            .insert("-1".into(), MatchPlayer { id: Some(-1), ..ai });
        assert!(match_score(&with_ai, &HashMap::new()).players.is_empty());
        let mut timed = report(regular);
        timed.total_play_time_in_sec = None;
        (timed.start_time, timed.end_time) = (Some(1_700_000_000), Some(1_700_001_200));
        assert_eq!(match_score(&timed, &HashMap::new()).players.len(), 10);
    }

    #[test]
    fn support_share_uses_recorded_cost_then_catalogue_price() {
        let kind = |category, role, base_cost| UnitKind {
            name: None,
            category: Some(category),
            role,
            base_cost,
        };
        let catalog = HashMap::from([
            (10, kind(6, None, Some(300))),     // 固定翼
            (11, kind(3, Some(15), Some(100))), // 防空
            (12, kind(5, Some(71), Some(80))),  // 运输直升机
            (13, kind(5, Some(70), Some(200))), // 攻击直升机
            (14, kind(0, Some(100), Some(50))), // 无人机
            (20, kind(1, None, Some(40))),      // 步兵
            (21, kind(2, Some(11), Some(250))), // 坦克
            (30, kind(4, None, Some(999))),     // 非作战单位
        ]);
        let unit = |id, cost| UnitInstance {
            id: Some(id),
            cost,
            ..Default::default()
        };
        let mut player = MatchPlayer::default();
        for (key, instance) in [
            ("a", unit(10, Some(350))),
            ("b", unit(11, None)),
            ("c", unit(12, None)),
            ("d", unit(13, None)),
            ("e", unit(14, None)),
            ("f", unit(20, Some(60))),
            ("g", unit(21, None)),
            ("h", unit(30, None)),
            ("i", unit(77, Some(500))),
        ] {
            player.unit_data.insert(key.into(), instance);
        }
        // 支援 350 + 100 + 200 + 50 = 700；前线 80 + 60 + 250 = 390。
        let share = support_share(&player, &catalog).expect("有出兵");
        assert!(close(share, 700.0 / 1090.0));
        assert_eq!(support_share(&MatchPlayer::default(), &catalog), None);
        assert_eq!(support_share(&player, &HashMap::new()), None);
    }

    /// 比赛摘要：Alpha 是 0–4，Bravo 是 5–9；每人 (击毁分, 损失分, 占点)。
    fn summary(id: u64, players: [(i64, i64, i64); 10]) -> MatchListEntry {
        let mut data = MatchSummary {
            total_play_time_in_sec: Some(1800),
            ..Default::default()
        };
        for (index, (kills, losses, objectives)) in players.into_iter().enumerate() {
            data.data.insert(
                (900_100 + index).to_string(),
                MatchSummaryPlayer {
                    id: Some(900_100 + index as i64),
                    team_id: Some(i64::from(index >= 5)),
                    old_rating: Some(2000.0),
                    new_rating: Some(2010.0),
                    destruction_score: Some(kills),
                    losses_score: Some(losses),
                    objectives_captured: Some(objectives),
                    ..Default::default()
                },
            );
        }
        MatchListEntry {
            match_id: Some(id.to_string()),
            data: Some(data),
        }
    }

    #[test]
    fn match_summaries_score_like_full_reports_and_skip_unusable_matches() {
        let players = [
            (6000, 2000, 2),
            (4000, 3000, 1),
            (4000, 3000, 1),
            (3000, 3000, 1),
            (3000, 4000, 0),
            (3000, 4000, 1),
            (3000, 4000, 1),
            (3000, 4000, 1),
            (3000, 4000, 1),
            (3000, 4000, 1),
        ];
        let from_report =
            match_score(&report(players), &HashMap::new()).players[&PlayerId(900_100)].0;
        let mut short = summary(900_002, players);
        short.data.as_mut().expect("摘要").total_play_time_in_sec = Some(599);
        let mut casual = summary(900_003, players);
        casual.data.as_mut().expect("摘要").match_type = Some(2);
        let mut unrated = summary(900_004, players);
        unrated
            .data
            .as_mut()
            .expect("摘要")
            .data
            .get_mut("900105")
            .expect("玩家")
            .old_rating = None;
        let feed = PlayerMatchesResponse {
            matches: vec![
                summary(900_001, players),
                short,
                casual,
                unrated,
                MatchListEntry::default(),
            ],
            ..Default::default()
        };
        let scores = feed_performances(PlayerId(900_100), &feed);
        assert_eq!(scores.len(), 1);
        assert_eq!(scores[0].0, MatchId(900_001));
        assert!(close(scores[0].1, from_report));
        assert!(feed_performances(PlayerId(900_199), &feed).is_empty());
    }

    #[test]
    fn a_looked_up_player_is_rated_from_match_summaries() {
        let store = Store::open_in_memory().expect("内存库");
        let cache = Cache::default();
        let player = PlayerId(900_100);
        // 没有生涯统计，也没有本地战报：查询之前没有评级。
        assert!(
            ratings(&store, &cache, vec![player])
                .expect("评级")
                .is_empty()
        );
        cache.set_feed(
            player,
            vec![
                (MatchId(900_001), 0.2),
                (MatchId(900_002), 0.1),
                (MatchId(900_003), 0.3),
            ],
            Timestamp::from_millis(1),
        );
        let rating = ratings(&store, &cache, vec![player]).expect("评级")[&player].clone();
        assert_eq!((rating.matches, rating.summaries), (3, 3));
        assert_eq!(rating.style, None);
        assert!((rating.score - (50.0 + 200.0 * 0.6 / 11.0)).abs() < 0.06);
        // 别的玩家不受影响。
        assert!(
            ratings(&store, &cache, vec![PlayerId(900_101)])
                .expect("评级")
                .is_empty()
        );
    }

    /// 一页比赛摘要的 JSON：前 `valid` 场是有效排位，其余 `short` 场时长不足。
    fn page(first_id: u64, valid: u64, short: u64, total: i64) -> serde_json::Value {
        let players: serde_json::Map<String, serde_json::Value> = (0..10)
            .map(|index| {
                (
                    (900_100 + index).to_string(),
                    serde_json::json!({
                        "Id": 900_100 + index,
                        "TeamId": i64::from(index >= 5),
                        "OldRating": 2000.0,
                        "NewRating": 2010.0,
                        "DestructionScore": 3000 + 100 * index,
                        "LossesScore": 2500,
                        "ObjectivesCaptured": 1,
                    }),
                )
            })
            .collect();
        let matches: Vec<_> = (0..valid + short)
            .map(|index| {
                serde_json::json!({
                    "matchId": (first_id + index).to_string(),
                    "data": {
                        "TotalPlayTimeInSec": if index < valid { 1800 } else { 120 },
                        "Data": players,
                    },
                })
            })
            .collect();
        serde_json::json!({ "matches": matches, "totalCount": total })
    }

    async fn feed_server(pages: [(u32, serde_json::Value, u64); 2]) -> wiremock::MockServer {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        for (offset, body, times) in pages {
            Mock::given(method("GET"))
                .and(path("/api/players/matches"))
                .and(query_param("offset", offset.to_string()))
                .and(query_param("limit", "50"))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .expect(times)
                .mount(&server)
                .await;
        }
        server
    }

    fn feed_client(server: &wiremock::MockServer) -> BatraceClient {
        BatraceClient::new(bax_batrace::ClientConfig {
            upstream: None,
            base_url: server.uri(),
            ..Default::default()
        })
        .expect("client")
    }

    #[tokio::test]
    async fn only_distinct_local_and_feed_matches_count_toward_the_second_page() {
        // 本地已有 19 场。第一页完全重复时翻页，哪怕只有一场新比赛也已凑够 20 场。
        let local: HashSet<_> = (900_000..900_019).map(MatchId).collect();
        for (first_id, second_requests) in [(900_000, 1), (900_015, 0)] {
            let server = feed_server([
                (0, page(first_id, 5, 45, 100), 1),
                (50, page(900_050, 1, 0, 100), second_requests),
            ])
            .await;
            let (feed, error) = fetch_feed(&feed_client(&server), PlayerId(900_103), &local)
                .await
                .expect("摘要");
            assert!(error.is_none());
            assert_eq!(feed.len(), 5 + second_requests as usize);
            server.verify().await;
        }
    }

    #[test]
    fn only_usable_archives_count_toward_the_roster_target() {
        let mut store = Store::open_in_memory().expect("内存库");
        let cache = Cache::default();
        let player = PlayerId(900_103);
        let at = Timestamp::from_millis(1);
        let history = page(900_000, 20, 30, 50);
        let entries = history["matches"].as_array().expect("比赛");
        for entry in entries.iter().rev() {
            let id: MatchId = entry["matchId"]
                .as_str()
                .expect("比赛 ID")
                .parse()
                .expect("ID");
            let raw = serde_json::json!({"matchInfo": entry["data"]}).to_string();
            store
                .save_report(id, &raw, Default::default(), at)
                .expect("保存");
            if id == MatchId(900_020) {
                assert_eq!(
                    store.rated_player_report_ids(player).expect("索引").len(),
                    30
                );
                assert!(
                    local_sample_ids(&store, &cache, player)
                        .expect("有效场次")
                        .is_empty()
                );
            } else if id == MatchId(900_001) {
                assert_eq!(
                    local_sample_ids(&store, &cache, player)
                        .expect("有效场次")
                        .len(),
                    19
                );
            }
        }
        let ids = local_sample_ids(&store, &cache, player).expect("有效场次");
        assert_eq!(ids, (900_000..900_020).map(MatchId).collect());
        // 第一场有可用完整战报，第二场只有摘要可用于评级。
        cache.set_feed(
            player,
            vec![(MatchId(900_000), 0.1), (MatchId(900_020), 0.2)],
            at,
        );
        let rating = ratings(&store, &cache, vec![player]).expect("评级");
        assert_eq!(
            (rating[&player].matches, rating[&player].summaries),
            (21, 1)
        );
    }

    #[tokio::test]
    async fn a_thin_first_page_is_topped_up_from_the_next_page() {
        let mut first = page(900_000, 5, 45, 100);
        // 上游省略总数时，满页仍可能有下一页。
        first
            .as_object_mut()
            .expect("分页对象")
            .remove("totalCount");
        let server = feed_server([(0, first, 1), (50, page(900_050, 30, 20, 100), 1)]).await;
        let (feed, error) = fetch_feed(&feed_client(&server), PlayerId(900_103), &HashSet::new())
            .await
            .expect("feed");
        assert!(error.is_none());
        assert_eq!(feed.len(), 35);
        assert_eq!(feed[0].0, MatchId(900_000));
        assert_eq!(feed[5].0, MatchId(900_050));
        server.verify().await;
    }

    #[tokio::test]
    async fn a_first_page_with_enough_matches_needs_no_second_request() {
        let server = feed_server([
            (0, page(900_000, WANTED_MATCHES as u64, 30, 100), 1),
            (50, page(900_050, 30, 20, 100), 0),
        ])
        .await;
        let (feed, _) = fetch_feed(&feed_client(&server), PlayerId(900_103), &HashSet::new())
            .await
            .expect("feed");
        assert_eq!(feed.len(), WANTED_MATCHES);
        server.verify().await;
    }

    #[tokio::test]
    async fn a_short_history_ends_after_one_page() {
        // 只有 7 场记录：不再问下一页。
        let server = feed_server([
            (0, page(900_000, 4, 3, 7), 1),
            (7, page(900_050, 1, 0, 7), 0),
        ])
        .await;
        let (feed, _) = fetch_feed(&feed_client(&server), PlayerId(900_103), &HashSet::new())
            .await
            .expect("feed");
        assert_eq!(feed.len(), 4);
        server.verify().await;
    }
}
