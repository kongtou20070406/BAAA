//! Gross deployment value by original owner and base model. A NULL index marks an
//! incomplete player-game; it must never contribute a partially priced denominator.
use crate::Result;
use bax_core::loadout;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Default)]
struct Instance<'a> {
    holder: Option<(i64, &'a Value)>,
    origin: Option<(i64, &'a Value)>,
    ambiguous: bool,
}

fn price(version: Option<&str>, model: i64, detail: &Value, transfer: &Value) -> Option<i64> {
    if let Some(cost) = loadout::recorded_cost(detail.get("Cost"))
        .or_else(|| loadout::recorded_cost(transfer.get("Cost")))
    {
        return Some(cost);
    }
    if version != Some(loadout::VERSION) {
        return None;
    }
    let options = detail
        .get("OptionIds")
        .filter(|v| !v.is_null())
        .or_else(|| transfer.get("OptionIds").filter(|v| !v.is_null()));
    let selected = match options {
        None => Vec::new(),
        Some(list) => list
            .as_array()?
            .iter()
            .map(Value::as_i64)
            .collect::<Option<Vec<_>>>()?,
    };
    loadout::price(version, model, &selected)
}

fn model_values(raw: &str, version: Option<&str>) -> BTreeMap<i64, BTreeMap<i64, i64>> {
    // Most pre-1.3 archives have neither a recorded version nor an instance price.
    // Escaped property names still go through the JSON parser.
    if version != Some(loadout::VERSION) && !raw.contains("\"Cost\"") && !raw.contains("\\u") {
        return BTreeMap::new();
    }
    let Ok(report) = serde_json::from_str::<Value>(raw) else {
        return BTreeMap::new();
    };
    let Some(players) = report.pointer("/matchInfo/Data").and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    let mut instances = HashMap::<&str, Instance>::new();
    let mut incomplete = BTreeSet::new();
    for (key, p) in players {
        let Some(player) = p["Id"].as_i64().or_else(|| key.parse().ok()) else {
            continue;
        };
        for (field, transferred) in [("UnitData", false), ("TransferredUnits", true)] {
            let Some(records) = p[field].as_object() else {
                continue;
            };
            for (key, unit) in records {
                let record = instances.entry(key).or_default();
                let slot = if transferred {
                    &mut record.origin
                } else {
                    &mut record.holder
                };
                if let Some((previous, _)) = slot.replace((player, unit)) {
                    incomplete.extend([previous, player]);
                    record.ambiguous = true;
                }
            }
        }
    }
    let mut sums = BTreeMap::<i64, BTreeMap<i64, i64>>::new();
    for record in instances.into_values() {
        let Some((owner, transfer)) = record.origin.or(record.holder) else {
            continue;
        };
        if record.ambiguous {
            incomplete.insert(owner);
            continue;
        }
        if owner < 0 || incomplete.contains(&owner) {
            continue;
        }
        let (_, detail) = record.holder.unwrap_or((owner, transfer));
        let Some(model) = detail["Id"].as_i64() else {
            incomplete.insert(owner);
            continue;
        };
        if transfer["Id"].as_i64().is_some_and(|v| v != model) {
            incomplete.insert(owner);
            continue;
        }
        let total = sums.entry(owner).or_default().entry(model).or_default();
        if let Some(value) =
            price(version, model, detail, transfer).and_then(|v| total.checked_add(v))
        {
            *total = value;
        } else {
            incomplete.insert(owner);
        }
    }
    sums.retain(|id, _| !incomplete.contains(id));
    sums
}

fn write(conn: &Connection, id: i64, raw: &str, version: Option<&str>) -> Result<()> {
    let mut update = conn.prepare_cached(
        "UPDATE report_player_units SET model_values=?3 WHERE match_id=?1 AND player_id=?2",
    )?;
    for (player, models) in model_values(raw, version) {
        update.execute(params![
            id,
            player,
            serde_json::to_string(&models).expect("numeric map")
        ])?;
    }
    Ok(())
}

pub(crate) fn saved(conn: &Connection, id: i64, raw: &str) -> Result<()> {
    let version: Option<String> = conn
        .query_row("SELECT game_version FROM matches WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?
        .flatten();
    write(conn, id, raw, version.as_deref())
}

pub(crate) fn version_changed(conn: &Connection, id: i64, version: Option<&str>) -> Result<()> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT raw FROM match_reports WHERE match_id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(raw) = raw {
        conn.execute(
            "UPDATE report_player_units SET model_values=NULL WHERE match_id=?1",
            [id],
        )?;
        write(conn, id, &raw, version)?;
    }
    Ok(())
}

pub(crate) fn backfill(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("SELECT r.match_id,r.raw,m.game_version FROM match_reports r LEFT JOIN matches m ON m.id=r.match_id")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        write(
            conn,
            r.get(0)?,
            &r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?.as_deref(),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_transfers_and_partial_loadouts_only_invalidate_affected_players() {
        let raw = r#"{"matchInfo":{"Data":{
           "1":{"TransferredUnits":{"moved":{"Id":3}},"UnitData":{"a":{"Id":2,"Cost":1}}},
           "2":{"TransferredUnits":{"moved":{"Id":3}},"UnitData":{"b":{"Id":2,"Cost":1}}},
           "3":{"UnitData":{"moved":{"Id":3,"Cost":40},"c":{"Id":2,"Cost":0}}},
           "4":{"UnitData":{"d":{"Id":2,"Cost":60},"unknown":{"Id":3,"OptionIds":[470]}}}
        }}}"#;
        assert_eq!(
            model_values(raw, Some(loadout::VERSION)),
            BTreeMap::from([(3, BTreeMap::from([(2, 0)]))])
        );
    }
}
