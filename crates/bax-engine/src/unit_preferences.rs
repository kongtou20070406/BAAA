use crate::postmatch;
use bax_core::report::UnitKind;
use bax_core::{PlayerId, report::UnitClass};
use bax_store::Store;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// 八类兵种在有效排位中的场均出兵价值占比，按兵种对应雷达图上的参考基准。
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UnitPreference {
    pub percents: BTreeMap<UnitClass, f64>,
    pub games: u32,
}

const CLASSES: [UnitClass; 8] = [
    UnitClass::Recon,
    UnitClass::Infantry,
    UnitClass::Ifv,
    UnitClass::Tank,
    UnitClass::Artillery,
    UnitClass::AirDefense,
    UnitClass::Helicopter,
    UnitClass::Jet,
];

#[derive(Default)]
pub(super) struct Shares {
    sums: [f64; CLASSES.len()],
    games: u32,
}

impl Shares {
    pub(super) fn add_game(&mut self, deployments: impl Iterator<Item = (UnitClass, i64)>) -> bool {
        let mut values = [0_i128; CLASSES.len()];
        for (class, value) in deployments {
            if let Some(i) = CLASSES.iter().position(|&c| c == class) {
                values[i] += i128::from(value);
            }
        }
        let total: i128 = values.iter().sum();
        if total > 0 {
            self.games += 1;
            for (sum, value) in self.sums.iter_mut().zip(values) {
                *sum += value as f64 / total as f64;
            }
        }
        total > 0
    }

    pub(super) fn preference(self) -> Option<UnitPreference> {
        if self.games == 0 {
            return None;
        }
        Some(UnitPreference {
            games: self.games,
            percents: CLASSES
                .into_iter()
                .zip(self.sums)
                .map(|(class, sum)| (class, sum * 100.0 / f64::from(self.games)))
                .collect(),
        })
    }
}

pub(crate) fn class_values(
    catalog: &HashMap<i64, UnitKind>,
    models: &BTreeMap<i64, i64>,
) -> Option<BTreeMap<UnitClass, i64>> {
    let mut classes = BTreeMap::<UnitClass, i64>::new();
    for (model, value) in models {
        let kind = catalog.get(model)?;
        let total = classes
            .entry(UnitClass::of(kind.category, kind.role))
            .or_default();
        *total = total.checked_add(*value)?;
    }
    Some(classes)
}

pub fn preferences(
    store: &Store,
    ids: &[PlayerId],
) -> bax_store::Result<BTreeMap<PlayerId, UnitPreference>> {
    let catalog = postmatch::cached_catalog(store)?;
    let mut players = BTreeMap::<PlayerId, Shares>::new();
    if !catalog.is_empty() {
        store.visit_ranked_values(ids, |id, models| {
            if let Some(values) = class_values(&catalog, &models) {
                players.entry(id).or_default().add_game(values.into_iter());
            }
        })?;
    }
    Ok(players
        .into_iter()
        .filter_map(|(id, shares)| Some((id, shares.preference()?)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_uses_ranked_original_owners_and_only_requested_players() -> bax_store::Result<()> {
        use bax_core::{MatchId, Timestamp};
        let mut store = Store::open_in_memory()?;
        let at = Timestamp::from_millis(1000);
        let ids = [PlayerId(1), PlayerId(2), PlayerId(3), PlayerId(4)];
        let ranked = r#"{"matchInfo":{"Data":{
            "1":{"TransferredUnits":{"shared":{"Id":10}}},
            "2":{"UnitData":{"shared":{"Id":10,"Cost":300},"own":{"Id":20,"Cost":45}}},
            "3":{"UnitData":{"unknown":{"Id":30,"Cost":25}}},
            "5":{"UnitData":{"extra":{"Id":10,"Cost":35}}}
        }}}"#;
        for (id, raw) in [
            (1, ranked.to_owned()),
            (2, ranked.replace("\"Data\"", "\"Type\":1,\"Data\"")),
            (3, ranked.replace("\"5\":", "\"-5\":")),
        ] {
            store.save_report_with_players(MatchId(id), &raw, Default::default(), at)?;
        }
        assert!(preferences(&store, &ids)?.is_empty());
        store.set_reference(
            postmatch::UNITS_KEY,
            r#"{"units":[{"id":10,"category_type":6},{"id":20,"category_type":1}]}"#,
            at,
        )?;
        let results = preferences(&store, &ids)?;
        assert_eq!(results.len(), 2);
        for (id, class) in [(1, UnitClass::Jet), (2, UnitClass::Infantry)] {
            let result = &results[&PlayerId(id)];
            assert_eq!(result.games, 1);
            assert_eq!(result.percents[&class], 100.);
        }
        Ok(())
    }

    #[test]
    fn weights_matches_equally_and_ignores_non_combat_deployments() {
        let mut shares = Shares::default();
        shares.add_game([(UnitClass::Transport, 10), (UnitClass::Other, 3)].into_iter());
        assert!(shares.preference().is_none());
        let mut shares = Shares::default();
        for game in [
            vec![(UnitClass::Jet, 10), (UnitClass::Supply, 100)],
            vec![(UnitClass::Infantry, 1)],
            vec![(UnitClass::Infantry, 2), (UnitClass::Jet, 2)],
            vec![(UnitClass::Other, 5)],
        ] {
            shares.add_game(game.into_iter());
        }
        let preference = shares.preference().expect("eligible games");
        assert_eq!(preference.games, 3);
        assert_eq!(preference.percents[&UnitClass::Infantry], 50.);
        assert_eq!(preference.percents[&UnitClass::Jet], 50.);
        assert_eq!(preference.percents[&UnitClass::Recon], 0.);
    }
}
