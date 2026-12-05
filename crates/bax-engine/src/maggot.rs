use std::collections::BTreeMap;

use bax_batrace::model::{MatchInfo, MatchPlayer, MatchReportResponse};
use bax_core::{MatchId, PlayerId, Team};
use bax_store::{Store, StoreError};

const MATCH_GOAL: usize = 12;
const OBJECTIVE_VALUE: i64 = 1000;

pub(crate) fn scores(
    store: &Store,
    players: Vec<PlayerId>,
) -> Result<BTreeMap<PlayerId, f64>, StoreError> {
    let mut scores = BTreeMap::new();
    let mut ranks_by_match = BTreeMap::<MatchId, BTreeMap<PlayerId, f64>>::new();
    for player in players {
        let reports = store.rated_player_report_ids(player)?;
        if reports.len() < MATCH_GOAL {
            continue;
        }
        let mut ranks = Vec::with_capacity(MATCH_GOAL);
        for id in reports {
            if let std::collections::btree_map::Entry::Vacant(entry) = ranks_by_match.entry(id) {
                let ranks = store
                    .report(id)?
                    .and_then(|raw| serde_json::from_str::<MatchReportResponse>(&raw.raw).ok())
                    .and_then(|response| response.match_info)
                    .map_or_else(BTreeMap::new, |info| team_ranks(&info));
                entry.insert(ranks);
            }
            if let Some(&rank) = ranks_by_match[&id].get(&player) {
                ranks.push(rank);
                if ranks.len() == MATCH_GOAL {
                    break;
                }
            }
        }
        if let Some(score) = score_from_ranks(&ranks) {
            scores.insert(player, score);
        }
    }
    Ok(scores)
}

fn score_from_ranks(ranks: &[f64]) -> Option<f64> {
    (ranks.len() == MATCH_GOAL).then(|| {
        let average_rank = ranks.iter().sum::<f64>() / MATCH_GOAL as f64;
        let angle = std::f64::consts::PI * (average_rank - 1.0) / 4.0;
        1.0 + 4.5 * (1.0 - angle.cos())
    })
}

fn team_ranks(info: &MatchInfo) -> BTreeMap<PlayerId, f64> {
    let roster: BTreeMap<_, _> = info.players().collect();
    let mut ranks = BTreeMap::new();
    if info.data.len() != 10
        || [Team::Alpha, Team::Bravo]
            .into_iter()
            .any(|team| roster.values().filter(|p| p.team() == Some(team)).count() != 5)
    {
        return ranks;
    }
    for team in [Team::Alpha, Team::Bravo] {
        let Some(teammates) = roster
            .iter()
            .filter(|(_, p)| p.team() == Some(team))
            .map(|(&id, p)| Some((id, contribution(p)?)))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        for &(id, score) in &teammates {
            let above = teammates.iter().filter(|p| p.1 > score).count();
            let tied = teammates.iter().filter(|p| p.1 == score).count();
            ranks.insert(id, 1.0 + above as f64 + (tied - 1) as f64 / 2.0);
        }
    }
    ranks
}

fn contribution(player: &MatchPlayer) -> Option<i64> {
    // 官方战报会省略零值。有明确的击毁或损失却缺少对应经济时，无法比较。
    let kills = player
        .destruction_score
        .or_else(|| (player.destruction.unwrap_or(0) == 0).then_some(0))?;
    let losses = player
        .losses_score
        .or_else(|| (player.losses.unwrap_or(0) == 0).then_some(0))?;
    let objectives = player.objectives_captured.unwrap_or(0);
    kills
        .checked_sub(losses)?
        .checked_add(objectives.checked_mul(OBJECTIVE_VALUE)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occupancy_changes_rank_and_ties_share_their_average_rank() {
        let mut report = MatchInfo::default();
        for (id, (kills, losses, objectives)) in [
            (3000, 2500, 2),
            (5000, 3000, 0),
            (4500, 3000, 1),
            (6000, 1000, 0),
            (0, 1000, 0),
        ]
        .into_iter()
        .enumerate()
        {
            report.data.insert(
                id.to_string(),
                MatchPlayer {
                    destruction_score: Some(kills),
                    losses_score: Some(losses),
                    objectives_captured: Some(objectives),
                    ..Default::default()
                },
            );
            report.data.insert(
                (id + 5).to_string(),
                MatchPlayer {
                    team_id: Some(1),
                    destruction_score: Some(9000),
                    ..Default::default()
                },
            );
        }
        let rank = team_ranks(&report)[&PlayerId(0)];
        assert_eq!(contribution(&report.data["0"]), Some(2500));
        assert_eq!(rank, 2.5);
        assert!(score_from_ranks(&[rank; 11]).is_none());
        assert_eq!(
            format!(
                "{:.1}",
                score_from_ranks(&[rank; 12]).expect("12 场有效样本")
            ),
            "3.8"
        );
    }
}
