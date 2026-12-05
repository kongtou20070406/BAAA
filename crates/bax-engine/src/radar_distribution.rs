use crate::{
    postmatch,
    unit_preferences::{self, Shares},
};
use bax_core::{MatchId, PlayerId, report::UnitClass};
use bax_store::Store;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct AxisDistribution {
    values: Vec<f64>,
    player_games: u64,
    matches: usize,
}

impl AxisDistribution {
    fn push(&mut self, mean: f64, games: u32) {
        self.values.push(mean);
        self.player_games += u64::from(games);
    }
}

#[derive(Debug, Default, Serialize)]
pub struct RadarDistributions {
    #[serde(flatten)]
    combat: BTreeMap<&'static str, AxisDistribution>,
    #[serde(flatten)]
    preferences: BTreeMap<UnitClass, AxisDistribution>,
}

#[derive(Default)]
struct PlayerTotals {
    combat: [f64; 3],
    combat_games: u32,
    efficiency: f64,
    efficiency_games: u32,
    preference: Shares,
}

pub(crate) fn from_archive(store: &Store) -> bax_store::Result<RadarDistributions> {
    let catalog = postmatch::cached_catalog(store)?;
    let mut totals = BTreeMap::<PlayerId, PlayerTotals>::new();
    let mut combat_matches = HashSet::<MatchId>::new();
    let mut efficiency_matches = HashSet::new();
    let mut preference_matches = HashSet::new();
    store.visit_radar_games(|game| {
        let player = totals.entry(game.player).or_default();
        if game.deployed > 0 {
            player.combat_games += 1;
            player.combat[0] += game.kills as f64;
            player.combat[1] += game.objectives as f64;
            player.combat[2] += 100. * (1. - game.losses as f64 / game.deployed as f64).max(0.);
            combat_matches.insert(game.match_id);
            if let (Some(score), Some(seconds)) = (
                game.spawned_score.filter(|s| *s >= 0),
                game.duration_secs.filter(|s| *s > 0),
            ) {
                player.efficiency_games += 1;
                player.efficiency += score as f64 * 60. / seconds as f64;
                efficiency_matches.insert(game.match_id);
            }
        }
        if let Some(values) = game
            .model_values
            .and_then(|m| unit_preferences::class_values(&catalog, &m))
        {
            if player.preference.add_game(values.into_iter()) {
                preference_matches.insert(game.match_id);
            }
        }
    })?;
    let mut result = RadarDistributions::default();
    for p in totals.into_values() {
        if p.combat_games > 0 {
            for (key, sum) in ["kills", "objectives", "survival"]
                .into_iter()
                .zip(p.combat)
            {
                result
                    .combat
                    .entry(key)
                    .or_default()
                    .push(sum / f64::from(p.combat_games), p.combat_games);
            }
        }
        if p.efficiency_games > 0 {
            result.combat.entry("efficiency").or_default().push(
                p.efficiency / f64::from(p.efficiency_games),
                p.efficiency_games,
            );
        }
        if let Some(pref) = p.preference.preference() {
            for (class, value) in pref.percents {
                result
                    .preferences
                    .entry(class)
                    .or_default()
                    .push(value, pref.games);
            }
        }
    }
    for (key, axis) in &mut result.combat {
        axis.matches = if *key == "efficiency" {
            efficiency_matches.len()
        } else {
            combat_matches.len()
        };
        axis.values.sort_unstable_by(f64::total_cmp);
    }
    for axis in result.preferences.values_mut() {
        axis.matches = preference_matches.len();
        axis.values.sort_unstable_by(f64::total_cmp);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bax_core::Timestamp;

    #[test]
    fn player_means_use_only_eligible_games_for_each_axis() -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        let at = Timestamp::from_millis(1000);
        store.set_reference(
            postmatch::UNITS_KEY,
            r#"{"units":[{"id":10,"category_type":0},{"id":20,"category_type":1}]}"#,
            at,
        )?;
        let first = r#"{"matchInfo":{"TotalPlayTimeInSec":120,"Data":{
            "1":{"Destruction":10,"TotalSpawnedUnitScore":80,"UnitData":{"a":{"Id":10,"Cost":30},"b":{"Id":20,"Cost":70}}},
            "2":{"Destruction":20,"UnitData":{"c":{"Id":10,"Cost":100}}}
        }}}"#;
        let second = r#"{"matchInfo":{"Data":{
            "1":{"Destruction":30,"UnitData":{"d":{"Id":20,"Cost":200}}},
            "3":{"Destruction":22,"UnitData":{"e":{"Id":999,"Cost":100}}}
        }}}"#;
        for (id, raw, duration_secs) in [(1, first, Some(120)), (2, second, None)] {
            let meta = bax_store::ReportMeta {
                duration_secs,
                ..Default::default()
            };
            store.save_report_with_players(MatchId(id), raw, meta, at)?;
        }
        let dist = from_archive(&store)?;
        let recon = &dist.preferences[&UnitClass::Recon];
        assert_eq!(recon.values, [15., 100.]);
        assert_eq!((recon.player_games, recon.matches), (3, 2));
        assert_eq!(dist.combat["kills"].values, [20., 20., 22.]);
        assert_eq!(dist.combat["efficiency"].values, [40.]);
        Ok(())
    }
}
