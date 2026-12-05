//! 1.3.0 全兵种参数目录（547 单位 / 25 型防空雷达平台）。
//!
//! 与前端 `src/replay/unit-specs.json` 共享同一份只读数据源，并关联 `replay-tables.json` 的英文名称与分类，
//! 供后端分析、命令行工具与局内悬浮窗即时查表使用。

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const SPECS_JSON: &str = include_str!("../../../src/replay/unit-specs.json");
const TABLES_JSON: &str = include_str!("replay-tables.json");

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FowLayerConfig {
    pub opacity: f64,
    pub multiplay: f64,
    pub height_wu: f64,
    pub cover: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FowConfig {
    pub world_to_display_scale: f64,
    pub forest: FowLayerConfig,
    pub building: FowLayerConfig,
    pub smoke: FowLayerConfig,
    pub min_detection_dist_wu: f64,
    pub spotted_penalty: f64,
    pub max_flash: f64,
    pub max_anti_visible: f64,
    pub plane_low_alt_wu: f64,
    pub plane_high_alt_wu: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct UnitSpec {
    pub id: u32,
    pub name: String,
    pub unit_type: i32,
    pub role: i32,
    pub category: i32,
    pub optics_ground: f64,
    pub optics_low_alt: f64,
    pub optics_high_alt: f64,
    pub stealth: f64,
    pub radar_low_alt: f64,
    pub radar_high_alt: f64,
    pub is_air_defense_radar: bool,
    pub cost: f64,
    pub hp: f64,
    pub armor: f64,
    pub front_kin_armor: f64,
    pub speed_road: f64,
    pub speed_offroad: f64,
    pub weight_kg: f64,
    pub length_m: f64,
    pub width_m: f64,
    pub height_m: f64,
    pub country_id: u32,
}

#[derive(Debug)]
pub struct UnitCatalog {
    pub version: String,
    pub fow_config: FowConfig,
    units: BTreeMap<u32, UnitSpec>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSpecsFile {
    version: String,
    fow_config: FowConfig,
    units: BTreeMap<String, [f64; 17]>,
}

#[derive(Deserialize)]
struct RawTablesFile {
    units: Vec<(u32, i32, i32, i32, i32, String)>,
}

impl UnitCatalog {
    fn load() -> Result<Self, serde_json::Error> {
        let raw_specs: RawSpecsFile = serde_json::from_str(SPECS_JSON)?;
        let raw_tables: RawTablesFile = serde_json::from_str(TABLES_JSON)?;
        let meta: BTreeMap<u32, (i32, i32, i32, String)> = raw_tables
            .units
            .into_iter()
            .map(|(id, unit_type, role, category, _seats, name)| {
                (id, (unit_type, role, category, name))
            })
            .collect();

        let mut units = BTreeMap::new();
        for (id_str, tuple) in raw_specs.units {
            let Ok(id) = id_str.parse::<u32>() else {
                continue;
            };
            let (unit_type, role, category, name) = meta
                .get(&id)
                .cloned()
                .unwrap_or_else(|| (0, 0, 0, format!("#{id}")));
            let radar_low_alt = tuple[4];
            let radar_high_alt = tuple[5];
            units.insert(
                id,
                UnitSpec {
                    id,
                    name,
                    unit_type,
                    role,
                    category,
                    optics_ground: tuple[0],
                    optics_low_alt: tuple[1],
                    optics_high_alt: tuple[2],
                    stealth: tuple[3],
                    radar_low_alt,
                    radar_high_alt,
                    is_air_defense_radar: radar_low_alt > 0.0 || radar_high_alt > 0.0,
                    cost: tuple[6],
                    hp: tuple[7],
                    armor: tuple[8],
                    front_kin_armor: tuple[9],
                    speed_road: tuple[10],
                    speed_offroad: tuple[11],
                    weight_kg: tuple[12],
                    length_m: tuple[13],
                    width_m: tuple[14],
                    height_m: tuple[15],
                    country_id: tuple[16].max(0.0) as u32,
                },
            );
        }

        Ok(Self {
            version: raw_specs.version,
            fow_config: raw_specs.fow_config,
            units,
        })
    }

    pub fn len(&self) -> usize {
        self.units.len()
    }

    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    pub fn get(&self, id: u32) -> Option<&UnitSpec> {
        self.units.get(&id)
    }

    pub fn all(&self) -> impl Iterator<Item = &UnitSpec> {
        self.units.values()
    }

    pub fn radar_units(&self) -> Vec<&UnitSpec> {
        self.units
            .values()
            .filter(|u| u.is_air_defense_radar)
            .collect()
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<&UnitSpec> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() || limit == 0 {
            return Vec::new();
        }
        let exact_id = q.parse::<u32>().ok();
        let mut out = Vec::new();
        if let Some(id) = exact_id
            && let Some(spec) = self.units.get(&id)
        {
            out.push(spec);
            if out.len() >= limit {
                return out;
            }
        }
        for spec in self.units.values() {
            if Some(spec.id) == exact_id {
                continue;
            }
            if spec.name.to_ascii_lowercase().contains(&q) {
                out.push(spec);
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }
}

static CATALOG: OnceLock<UnitCatalog> = OnceLock::new();

/// 返回内置的 1.3.0 全兵种参数目录。
pub fn catalog() -> &'static UnitCatalog {
    CATALOG.get_or_init(|| {
        UnitCatalog::load().expect("内置 unit-specs.json / replay-tables.json 无效")
    })
}

pub fn unit_spec(id: u32) -> Option<&'static UnitSpec> {
    catalog().get(id)
}

pub fn search_units(query: &str, limit: usize) -> Vec<&'static UnitSpec> {
    catalog().search(query, limit)
}

pub fn radar_units() -> Vec<&'static UnitSpec> {
    catalog().radar_units()
}

/// 掩体环境（仅对地面目标生效，对齐游戏 FowOfWarConfig 的 Forest/Building Cover = 2.0）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum CoverKind {
    #[default]
    Open,
    Forest,
    Building,
}

/// 目标所处的高度档位（对齐游戏光学三档：对地 / 对低空 / 对高空）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum AltitudeBand {
    Ground,
    LowAlt,
    HighAlt,
}

impl UnitSpec {
    /// 按兵种类型推导默认高度档位：步兵/载具/舰船为地面，直升机为低空，固定翼为高空。
    pub fn default_altitude(&self) -> AltitudeBand {
        match self.unit_type {
            8 => AltitudeBand::LowAlt,
            16 => AltitudeBand::HighAlt,
            _ => AltitudeBand::Ground,
        }
    }
}

/// 相互发现距离查询参数（与 `src/replay/visibility.ts` 保持同一套 FowOfWarConfig 口径）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SpottingQuery {
    pub observer_id: u32,
    pub target_id: u32,
    pub observer_altitude: Option<AltitudeBand>,
    pub target_altitude: Option<AltitudeBand>,
    pub observer_radar_on: bool,
    pub target_radar_on: bool,
    pub observer_cover: CoverKind,
    pub target_cover: CoverKind,
    pub observer_firing: bool,
    pub target_firing: bool,
}

/// 双方在无地形/树林遮挡开阔通视线下的双向发现距离（UI 显示米，1 wu = 2 UI m）。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SpottingResult {
    pub observer_id: u32,
    pub observer_name: String,
    pub target_id: u32,
    pub target_name: String,
    pub observer_altitude: AltitudeBand,
    pub target_altitude: AltitudeBand,
    pub observer_spots_target_m: f64,
    pub target_spots_observer_m: f64,
    /// 正值表示观察方先敌发现的距离优势（米），负值表示反被先发现。
    pub advantage_m: f64,
    pub observer_effective_optics_m: f64,
    pub target_effective_optics_m: f64,
    pub observer_effective_stealth: f64,
    pub target_effective_stealth: f64,
    pub observer_uses_radar: bool,
    pub target_uses_radar: bool,
    pub min_detection_dist_m: f64,
}

const FIRING_STEALTH_FACTOR: f64 = 0.42;
const MIN_EFFECTIVE_STEALTH: f64 = 0.32;

fn effective_stealth(
    spec: &UnitSpec,
    alt: AltitudeBand,
    cover: CoverKind,
    firing: bool,
    fow: &FowConfig,
) -> f64 {
    let mut stealth = if spec.stealth > 0.0 {
        spec.stealth
    } else {
        1.0
    };
    if alt == AltitudeBand::Ground {
        let mult = match cover {
            CoverKind::Open => 1.0,
            CoverKind::Forest => fow.forest.cover,
            CoverKind::Building => fow.building.cover,
        };
        stealth *= mult;
    }
    if firing {
        stealth = (stealth * FIRING_STEALTH_FACTOR).max(MIN_EFFECTIVE_STEALTH);
    }
    stealth.max(MIN_EFFECTIVE_STEALTH)
}

fn effective_optics(
    observer: &UnitSpec,
    observer_alt: AltitudeBand,
    observer_radar_on: bool,
    target_alt: AltitudeBand,
) -> (f64, bool) {
    match target_alt {
        AltitudeBand::Ground => (observer.optics_ground.max(0.0), false),
        AltitudeBand::LowAlt => {
            let passive = observer.optics_low_alt.max(0.0);
            if observer_radar_on && observer.radar_low_alt > passive {
                (observer.radar_low_alt, true)
            } else {
                (passive, false)
            }
        }
        AltitudeBand::HighAlt => {
            let passive = observer.optics_high_alt.max(0.0);
            let _ = observer_alt;
            if observer_radar_on && observer.radar_high_alt > passive {
                (observer.radar_high_alt, true)
            } else {
                (passive, false)
            }
        }
    }
}

fn detection_distance_m(optics_m: f64, target_stealth: f64, min_dist_m: f64) -> f64 {
    if optics_m <= 0.0 {
        return 0.0;
    }
    (optics_m / target_stealth.max(MIN_EFFECTIVE_STEALTH))
        .max(min_dist_m)
        .round()
}

/// 按 1.3.0 内置目录与 FowOfWarConfig 计算两单位在无遮挡通视线下的互见距离（UI 显示米）。
pub fn compute_mutual_spotting(query: &SpottingQuery) -> Option<SpottingResult> {
    let cat = catalog();
    let observer = cat.get(query.observer_id)?;
    let target = cat.get(query.target_id)?;
    let fow = &cat.fow_config;
    let min_dist_m = (fow.min_detection_dist_wu * fow.world_to_display_scale).round();

    let obs_alt = query
        .observer_altitude
        .unwrap_or_else(|| observer.default_altitude());
    let tgt_alt = query
        .target_altitude
        .unwrap_or_else(|| target.default_altitude());

    let obs_stealth = effective_stealth(
        observer,
        obs_alt,
        query.observer_cover,
        query.observer_firing,
        fow,
    );
    let tgt_stealth = effective_stealth(
        target,
        tgt_alt,
        query.target_cover,
        query.target_firing,
        fow,
    );

    let (obs_optics, obs_uses_radar) =
        effective_optics(observer, obs_alt, query.observer_radar_on, tgt_alt);
    let (tgt_optics, tgt_uses_radar) =
        effective_optics(target, tgt_alt, query.target_radar_on, obs_alt);

    let obs_spots_tgt = detection_distance_m(obs_optics, tgt_stealth, min_dist_m);
    let tgt_spots_obs = detection_distance_m(tgt_optics, obs_stealth, min_dist_m);

    Some(SpottingResult {
        observer_id: observer.id,
        observer_name: observer.name.clone(),
        target_id: target.id,
        target_name: target.name.clone(),
        observer_altitude: obs_alt,
        target_altitude: tgt_alt,
        observer_spots_target_m: obs_spots_tgt,
        target_spots_observer_m: tgt_spots_obs,
        advantage_m: obs_spots_tgt - tgt_spots_obs,
        observer_effective_optics_m: obs_optics,
        target_effective_optics_m: tgt_optics,
        observer_effective_stealth: (obs_stealth * 100.0).round() / 100.0,
        target_effective_stealth: (tgt_stealth * 100.0).round() / 100.0,
        observer_uses_radar: obs_uses_radar,
        target_uses_radar: tgt_uses_radar,
        min_detection_dist_m: min_dist_m,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_full_130_catalog_with_25_radar_platforms() {
        let cat = catalog();
        assert_eq!(cat.version, "1.3.0");
        assert_eq!(cat.len(), 547);
        assert_eq!(cat.fow_config.world_to_display_scale, 2.0);
        assert_eq!(cat.fow_config.min_detection_dist_wu, 45.0);

        let radars = cat.radar_units();
        assert_eq!(radars.len(), 25);

        let pantsir = cat.get(12).expect("Pantsir #12");
        assert!(pantsir.is_air_defense_radar);
        assert_eq!(pantsir.radar_low_alt, 4000.0);
        assert_eq!(pantsir.radar_high_alt, 4000.0);

        let heavy_sam = cat.get(156).expect("重型防空 #156");
        assert!(heavy_sam.is_air_defense_radar);
        assert_eq!(heavy_sam.radar_high_alt, 8000.0);

        let btr = cat.get(1).expect("BTR-82 #1");
        assert_eq!(btr.name, "BTR-82");
        assert!(!btr.is_air_defense_radar);
        assert_eq!(btr.optics_ground, 1200.0);
    }

    #[test]
    fn searches_by_id_and_case_insensitive_name() {
        let by_id = search_units("12", 5);
        assert!(!by_id.is_empty());
        assert_eq!(by_id[0].id, 12);

        let by_name = search_units("btr-82", 10);
        assert!(by_name.iter().any(|u| u.id == 1));
        assert!(search_units("   ", 5).is_empty());
        assert!(search_units("btr", 0).is_empty());
    }

    #[test]
    fn mutual_spotting_handles_radar_cover_and_firing() {
        // S-300V4 (#156) 雷达开启 vs 关闭探测高空 F-22 (#297)
        let radar_off = compute_mutual_spotting(&SpottingQuery {
            observer_id: 156,
            target_id: 297,
            observer_altitude: None,
            target_altitude: Some(AltitudeBand::HighAlt),
            observer_radar_on: false,
            target_radar_on: false,
            observer_cover: CoverKind::Open,
            target_cover: CoverKind::Open,
            observer_firing: false,
            target_firing: false,
        })
        .expect("S-300V4 vs F-22");
        let radar_on = compute_mutual_spotting(&SpottingQuery {
            observer_id: 156,
            target_id: 297,
            observer_altitude: None,
            target_altitude: Some(AltitudeBand::HighAlt),
            observer_radar_on: true,
            target_radar_on: false,
            observer_cover: CoverKind::Open,
            target_cover: CoverKind::Open,
            observer_firing: false,
            target_firing: false,
        })
        .expect("S-300V4 radar on vs F-22");
        assert!(!radar_off.observer_uses_radar);
        assert!(radar_on.observer_uses_radar);
        assert!(radar_on.observer_spots_target_m > radar_off.observer_spots_target_m);

        // 狙击手 (#68 Scout Snipers) 进林掩蔽 vs 坦克 (#13 T-14 Armata)：狙击手先发现得多；开火后隐蔽大幅下降
        let sniper_hidden = compute_mutual_spotting(&SpottingQuery {
            observer_id: 68,
            target_id: 13,
            observer_altitude: None,
            target_altitude: None,
            observer_radar_on: false,
            target_radar_on: false,
            observer_cover: CoverKind::Forest,
            target_cover: CoverKind::Open,
            observer_firing: false,
            target_firing: false,
        })
        .expect("Sniper vs T-14");
        let sniper_firing = compute_mutual_spotting(&SpottingQuery {
            observer_id: 68,
            target_id: 13,
            observer_altitude: None,
            target_altitude: None,
            observer_radar_on: false,
            target_radar_on: false,
            observer_cover: CoverKind::Forest,
            target_cover: CoverKind::Open,
            observer_firing: true,
            target_firing: false,
        })
        .expect("Sniper firing vs T-14");
        assert!(sniper_hidden.advantage_m > 1000.0);
        assert!(
            sniper_firing.target_spots_observer_m > sniper_hidden.target_spots_observer_m * 2.0
        );
        assert_eq!(sniper_hidden.min_detection_dist_m, 90.0);
    }
}
