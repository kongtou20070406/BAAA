//! Versioned BA-Units catalog shared by archive valuation and cooldown analysis.
use serde::Deserialize;
use std::{
    collections::{BTreeSet, HashMap},
    sync::LazyLock,
};

pub const VERSION: &str = "1.2.2.1";

#[derive(Debug, Deserialize)]
pub struct Unit {
    pub name: String,
    price: i64,
    modifier: f64,
    option_groups: usize,
}
#[derive(Debug, Deserialize)]
pub struct Upgrade {
    pub owner: i64,
    pub group: i64,
    price: i64,
    modifier: f64,
    replacement_modifier: Option<f64>,
}
#[derive(Debug, Deserialize)]
pub struct Airframe {
    pub refund_modifier: f64,
    pub fixed_ammo_power: f64,
}
#[derive(Debug, Deserialize)]
pub struct PlaneOption {
    pub refund_modifier: f64,
    // (mount slot, sum of quantity * ResupplyTime^5)
    pub pylons: Vec<(usize, f64)>,
}
#[derive(Debug, Deserialize)]
pub struct Catalog {
    pub units: HashMap<i64, Unit>,
    pub options: HashMap<i64, Upgrade>,
    pub pairs: Vec<HashMap<i64, usize>>,
    pub aircraft: HashMap<i64, Airframe>,
    pub wing_options: HashMap<i64, PlaneOption>,
}
pub static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("loadout/catalog.json")).expect("BA-Units catalog")
});
pub fn loadout_values(id: i64, unit: &Unit, options: &[i64]) -> Option<(i64, f64)> {
    let mut cost = unit.price;
    let mut chosen = BTreeSet::new();
    let mut replacement = None;
    let mut modifier = 0.;
    for option in options {
        let upgrade = CATALOG.options.get(option)?;
        if upgrade.owner != id || !chosen.insert(upgrade.group) {
            return None;
        }
        if let Some(value) = upgrade.replacement_modifier
            && replacement.replace(value).is_some()
        {
            return None;
        }
        cost += upgrade.price;
        modifier += upgrade.modifier;
    }
    if chosen.len() != unit.option_groups {
        return None;
    }
    Some((cost, replacement.unwrap_or(unit.modifier) + modifier))
}

/// Price a complete loadout only against its recorded game version.
pub fn price(version: Option<&str>, id: i64, options: &[i64]) -> Option<i64> {
    if version != Some(VERSION) {
        return None;
    }
    let (points, _) = loadout_values(id, CATALOG.units.get(&id)?, options)?;
    (points >= 0).then_some(points)
}

/// Normalise recorded nonnegative prices, including string-valued replay fields.
pub fn recorded_cost(value: Option<&serde_json::Value>) -> Option<i64> {
    let cost = match value? {
        serde_json::Value::Number(n) => n.as_i64().or_else(|| {
            let v = n.as_f64()?;
            (v.fract() == 0.0 && v >= 0.0 && v < i64::MAX as f64).then_some(v as i64)
        }),
        serde_json::Value::String(s) => s.parse().ok(),
        _ => None,
    };
    cost.filter(|v| *v >= 0)
}
