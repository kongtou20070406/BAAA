//! 发布给界面的状态快照。
//!
//! 快照描述当前这一刻界面需要的全部状态，体积很小（一场比赛十几名玩家）。
//! 每次变化发布一份完整的快照，带递增的修订号，窗口晚打开或重新加载时拿最新的一份就能对齐
//! （见 ADR-0004）。完整战报这类大块数据不放进快照，由界面按需另外读取。

use std::collections::BTreeMap;

use bax_batrace::ErrorKind;
use bax_core::{
    BattleClock, Connection, MatchId, Phase, PlayerId, ReminderOutcome, Team, Timestamp,
};
use bax_store::EncounterSummary;
use serde::Serialize;

use crate::profile::ProfileSummary;

/// 引擎状态的一份快照。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Snapshot {
    /// 每发布一次加一。
    pub revision: u64,
    pub log: LogStatus,
    /// 本机的 Steam 昵称。
    pub persona: Option<String>,
    pub game_version: Option<String>,
    /// 本机玩家的 ID：当前比赛里识别出的，或者以前记住的。
    pub self_id: Option<PlayerId>,
    pub api: ApiStatus,
    /// 全部提醒规则，以及它们在当前比赛里的情况。
    pub reminders: Vec<ReminderView>,
    /// 最近一次按时触发的提醒。界面看到 `seq` 变大就提示一次。
    pub alert: Option<AlertView>,
    /// 界面自己的设置（键以 `ui.` 开头），引擎只负责保存和分发。
    pub ui: BTreeMap<String, serde_json::Value>,
    /// 当前比赛；还没见过任何比赛时为 `None`。比赛结束后仍然保留，直到下一场开始。
    pub current: Option<MatchView>,
    /// 战后归档的情况。
    pub archive: ArchiveStatus,
    pub replay: Option<bax_core::ReplayMatch>,
}

/// 战后归档的情况。战报本身按需另外读取。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ArchiveStatus {
    /// 还在等战报的比赛数。
    pub pending: u32,
    /// 本次运行里最近存进来的战报。
    pub last_archived: Option<MatchId>,
    /// 归档的情况每变一次加一，界面看到它变了就重新读取比赛列表。
    pub seq: u64,
}

impl Snapshot {
    pub(crate) fn initial() -> Snapshot {
        Snapshot {
            revision: 0,
            log: LogStatus::default(),
            persona: None,
            game_version: None,
            self_id: None,
            api: ApiStatus::default(),
            reminders: Vec::new(),
            alert: None,
            ui: BTreeMap::new(),
            current: None,
            replay: None,
            archive: ArchiveStatus::default(),
        }
    }
}

/// 一条提醒规则，以及它在当前比赛里的情况。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReminderView {
    pub id: u32,
    pub label: String,
    /// 正式开局后多少秒。
    pub at_secs: u32,
    pub enabled: bool,
    /// 在当前比赛里到点的时刻；没有比赛或没有计时基准时为 `None`。
    pub fire_at: Option<Timestamp>,
    /// 当前比赛里的结果；还没到点时为 `None`。
    pub outcome: Option<ReminderOutcome>,
    pub outcome_at: Option<Timestamp>,
}

/// 一次按时触发的提醒。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AlertView {
    /// 本次运行里第几次提醒，从 1 开始。
    pub seq: u64,
    pub match_id: MatchId,
    pub rule_id: u32,
    pub label: String,
    pub at: Timestamp,
}

/// 日志读取的状态。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct LogStatus {
    /// 正在自动寻找日志目录。
    pub searching: bool,
    pub dir: Option<String>,
    /// 正在读的日志文件。
    pub file: Option<String>,
    /// 启动时对已有日志的补读已经完成，之后的事件都是实时的。
    pub ready: bool,
    /// 最近一次读取失败的原因；恢复后清除。
    pub error: Option<String>,
    // 文件模式下保留用户选择的路径，供读取失败或重试时显示。
    pub selected_file: Option<String>,
}

/// 接口请求的整体状态。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ApiStatus {
    pub in_flight: u32,
    pub queued: u32,
    /// 被限流后暂停到这个时刻。
    pub paused_until: Option<Timestamp>,
    /// 最近一次失败；之后有请求成功就清除。
    pub last_error: Option<ApiErrorView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ApiErrorView {
    pub kind: ErrorKind,
    pub message: String,
    pub at: Timestamp,
}

/// 当前比赛。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchView {
    pub labels: std::collections::BTreeMap<PlayerId, Vec<crate::labels::PlayerLabel>>,
    pub mode: crate::MatchMode,
    pub match_id: MatchId,
    pub phase: Phase,
    pub connection: Connection,
    /// 中途重连进入。
    pub rejoined: bool,
    pub map: Option<String>,
    pub scenario: Option<String>,
    pub deck: Option<String>,
    /// 正式开局的时刻。界面据此自己计时，不需要引擎每秒推送。
    pub clock: Option<BattleClock>,
    pub discovered_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    pub self_team: Option<Team>,
    /// 已收到正式名单中的玩家行。在此之前按日志 ID 预取的玩家队伍未知。
    pub roster_known: bool,
    /// 按日志名单的顺序。
    pub players: Vec<PlayerView>,
    /// Alpha 与 Bravo 两队的汇总。
    pub teams: Vec<TeamSummary>,
    // 日志只给出昵称的连接记录，正式名单到达后清空。
    pub connecting_names: Vec<String>,
    pub pending_names: std::collections::BTreeMap<String, NameStatus>,
    pub inferred_parties: Vec<Vec<PlayerId>>,
    // 正式名单前根据本地同队记录及已推测的组队关系归入我方的玩家，不含本人。
    pub inferred_teammates: Vec<PlayerId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum NameStatus {
    Searching,
    Missing,
    Unavailable,
}

/// 比赛里的一名玩家。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlayerView {
    pub id: PlayerId,
    /// 显示用的名字：接口资料里的名字优先，其次是这场比赛日志里的名字。
    pub name: Option<String>,
    /// 这场比赛日志里的名字；空名字为 `None`。
    pub log_name: Option<String>,
    pub team: Option<Team>,
    pub is_self: bool,
    /// 本地已有的资料摘要，可能是以前取得的。
    pub profile: Option<ProfileSummary>,
    pub profile_fetched_at: Option<Timestamp>,
    /// 资料是在这场比赛开始之后取得的。
    pub profile_current: bool,
    pub fetch: FetchState,
    /// 以前同场的次数，不含这一场。
    pub encounters: EncounterSummary,
    /// 用户写的备注。
    pub note: Option<String>,
    pub trace_count: Option<u32>,
}

pub(crate) fn inferred_teammates(
    players: &[PlayerView],
    parties: &[Vec<PlayerId>],
) -> Vec<PlayerId> {
    let mut candidates: Vec<_> = players
        .iter()
        .filter(|p| {
            let e = p.encounters;
            p.is_self || (e.as_teammate >= 3 && e.as_opponent <= e.as_teammate / 3)
        })
        .collect();
    candidates.sort_by_key(|p| {
        (
            !p.is_self,
            std::cmp::Reverse(p.encounters.as_teammate),
            p.encounters.as_opponent,
            p.id,
        )
    });
    let mut mine = Vec::new();
    for player in candidates {
        let group = parties
            .iter()
            .find(|party| party.contains(&player.id))
            .map_or(std::slice::from_ref(&player.id), Vec::as_slice);
        // 给本人留一席，已推测在一起的队伍要能整组放入。
        let teammates: Vec<_> = players
            .iter()
            .filter(|p| !p.is_self && group.contains(&p.id) && !mine.contains(&p.id))
            .map(|p| p.id)
            .collect();
        if mine.len() + teammates.len() <= 4 {
            mine.extend(teammates);
        }
    }
    mine
}

/// 一名玩家的资料请求进行到哪一步。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "state"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum FetchState {
    /// 没有请求在进行，也不需要请求。
    Idle,
    Queued,
    Fetching,
    /// 失败。`retry_at` 是计划重试的时刻，不再重试时为 `None`。
    Failed {
        kind: ErrorKind,
        retry_at: Option<Timestamp>,
    },
}

/// 一支队伍的汇总。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TeamSummary {
    pub team: Team,
    pub players: u32,
    /// 有 ELO 的人数。
    pub rated: u32,
    pub average_rating: Option<f64>,
}

impl TeamSummary {
    pub(crate) fn of(team: Team, players: &[PlayerView]) -> TeamSummary {
        let members = players.iter().filter(|p| p.team == Some(team));
        let mut count = 0u32;
        let mut ratings = Vec::new();
        for p in members {
            count += 1;
            if let Some(rating) = p.profile.as_ref().and_then(|profile| profile.rating) {
                ratings.push(rating);
            }
        }
        TeamSummary {
            team,
            players: count,
            rated: ratings.len() as u32,
            average_rating: (!ratings.is_empty())
                .then(|| ratings.iter().sum::<f64>() / ratings.len() as f64),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_teams_use_known_sides_and_keep_existing_parties_together() {
        let players: Vec<_> = [
            (0, 0),
            (3, 1),
            (0, 0),
            (99, 40),
            (2, 0),
            (10, 1),
            (0, 0),
            (0, 0),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (as_teammate, as_opponent))| PlayerView {
            id: PlayerId(index as u64 + 1),
            is_self: index == 0,
            team: None,
            encounters: EncounterSummary {
                total: as_teammate + as_opponent,
                as_teammate,
                as_opponent,
                ..Default::default()
            },
            name: None,
            log_name: None,
            profile: None,
            profile_fetched_at: None,
            profile_current: false,
            fetch: FetchState::Idle,
            note: None,
            trace_count: None,
        })
        .collect();
        assert_eq!(
            inferred_teammates(&players, &[]),
            [PlayerId(6), PlayerId(2)]
        );
        let parties = [
            vec![PlayerId(1), PlayerId(3)],
            vec![PlayerId(2), PlayerId(7), PlayerId(8)],
        ];
        // 本人和 3 的同组关系先占一席，6 是更常见的队友，剩下的两席放不下三人组。
        assert_eq!(
            inferred_teammates(&players, &parties),
            [PlayerId(3), PlayerId(6)]
        );
    }
}
