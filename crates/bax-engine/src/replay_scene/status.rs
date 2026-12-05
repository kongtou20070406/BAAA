use super::{Entity, EntityKind, Fields, Reader, Value, Wire, round_to, sized_packet};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::LazyLock};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    units: HashMap<i64, (Option<f64>, Option<f64>)>,
    armor_options: HashMap<i64, f64>,
}

static LIMITS: LazyLock<Limits> = LazyLock::new(|| {
    serde_json::from_str(include_str!("status-limits.json")).expect("内置单位状态上限表")
});

#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UnitStatusTrack {
    pub max_health: Option<f64>,
    pub max_stress: Option<f64>,
    pub health: Vec<(f64, f64)>,
    pub stress: Vec<(f64, f64)>,
    /// 时间、瞄准、装填、光学、机动。
    pub components: Vec<(f64, u8, u8, u8, u8)>,
}

fn add_value(samples: &mut Vec<(f64, f64)>, ms: i64, value: f64) {
    if value.is_finite() && samples.last().map(|s| s.1) != Some(value) {
        samples.push((ms as f64, value));
    }
}

impl UnitStatusTrack {
    pub(super) fn initial(fields: &Fields<'_>, unit: i64, options: &[i64], ms: i64) -> Wire<Self> {
        let (base_health, max_stress) = LIMITS.units.get(&unit).copied().unwrap_or_default();
        let max_health = options
            .iter()
            .rev()
            .find_map(|id| LIMITS.armor_options.get(id).copied())
            .or(base_health);
        let mut track = Self {
            max_health,
            max_stress,
            ..Self::default()
        };
        let has_health = fields.bytes(6).is_some_and(|v| v.len() == 4);
        if has_health {
            add_value(&mut track.health, ms, fields.f32(6));
        }
        if has_health || fields.bytes(16).is_some_and(|v| v.len() == 4) {
            add_value(&mut track.stress, ms, fields.f32(16));
        }
        if has_health || fields.bytes(17).is_some() {
            let mut levels = [0; 4];
            for &(tag, raw) in &fields.0 {
                let (17, Value::Bytes(raw)) = (tag, raw) else {
                    continue;
                };
                let item = Fields::parse(raw)?;
                // 网络枚举依次为光学、机动、瞄准、装填。
                let slot = item.int(1).unwrap_or(0) as usize;
                let value = item.int(2).unwrap_or(0);
                if let Some(&i) = [2, 3, 0, 1].get(slot) {
                    if (0..=2).contains(&value) {
                        levels[i] = value as u8;
                    }
                }
            }
            track.add_components(ms, levels);
        }
        Ok(track)
    }

    fn add_components(&mut self, ms: i64, levels: [u8; 4]) {
        let [a, b, c, d] = levels;
        if self
            .components
            .last()
            .is_none_or(|s| (s.1, s.2, s.3, s.4) != (a, b, c, d))
        {
            self.components.push((ms as f64, a, b, c, d));
        }
    }

    pub(super) fn aligned(mut self, seconds: impl Fn(i64) -> f64) -> Option<Self> {
        if self.health.is_empty() && self.stress.is_empty() && self.components.is_empty() {
            return None;
        }
        for t in self
            .health
            .iter_mut()
            .chain(&mut self.stress)
            .map(|s| &mut s.0)
            .chain(self.components.iter_mut().map(|s| &mut s.0))
        {
            *t = round_to(seconds(*t as i64), 1000.0);
        }
        Some(self)
    }
}

fn track_for<'a>(
    net: i64,
    index: &HashMap<i64, usize>,
    entities: &'a mut [Entity],
) -> Option<&'a mut UnitStatusTrack> {
    match &mut entities[*index.get(&net)?].kind {
        EntityKind::Unit { status, .. } => Some(status),
        _ => None,
    }
}

/// GalaxyVarsFrame v1 的实体变量块，单位字段 1、5 为血量与压制，补给堆字段 3 为库存。
pub(super) fn read_values(
    payload: &[u8],
    ms: i64,
    index: &HashMap<i64, usize>,
    entities: &mut [Entity],
) -> Wire<()> {
    let mut frame = sized_packet(payload, 2)?;
    if frame.byte()? != 1 {
        return Ok(());
    }
    let flags = frame.byte()?;
    if flags & 4 == 0 || flags & !15 != 0 {
        return Ok(());
    }
    if flags & 1 != 0 {
        frame.blob()?;
    }
    if flags & 2 != 0 {
        for _ in 0..frame.varint()? {
            frame.signed()?;
            frame.blob()?;
        }
    }
    for _ in 0..frame.varint()? {
        let net = frame.signed()?;
        let raw = frame.blob()?;
        let Some(values) = raw.strip_prefix(&[0xa2]) else {
            continue;
        };
        let Some(&i) = index.get(&net) else {
            continue;
        };
        let kind = &mut entities[i].kind;
        if matches!(kind, EntityKind::Missile { .. }) {
            continue;
        }
        let mut reader = Reader::new(values);
        while reader.pos < values.len() {
            let key = reader.byte()?;
            let bytes = reader.blob()?;
            let Ok(bytes) = bytes.try_into() else {
                continue;
            };
            let value = f64::from(f32::from_le_bytes(bytes));
            match (&mut *kind, key) {
                (EntityKind::Unit { status, .. }, 1) => add_value(&mut status.health, ms, value),
                (EntityKind::Unit { status, .. }, 5) => add_value(&mut status.stress, ms, value),
                (EntityKind::Supply(stock), 3) => stock.record(ms, value),
                _ => {}
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ComponentLevels {
    targeting: u8,
    loading: u8,
    optics: u8,
    mobility: u8,
}

pub(super) fn read_components(
    payload: &[u8],
    ms: i64,
    index: &HashMap<i64, usize>,
    entities: &mut [Entity],
) -> Wire<()> {
    let mut packet = sized_packet(payload, 2)?;
    let Some(track) = track_for(packet.signed()?, index, entities) else {
        return Ok(());
    };
    packet.varint()?; // 组件地址
    let size = packet.varint()?.checked_sub(1).ok_or("回放记录长度异常")?;
    let body = packet.take(usize::try_from(size).map_err(|_| "回放记录长度异常")?)?;
    let json = Reader::new(body).blob()?;
    let levels = if json.is_empty() {
        [0; 4]
    } else if let Ok(v) = serde_json::from_slice::<ComponentLevels>(json) {
        [v.targeting, v.loading, v.optics, v.mobility]
    } else {
        return Ok(());
    };
    if levels.iter().all(|v| *v <= 2) {
        track.add_components(ms, levels);
    }
    Ok(())
}
