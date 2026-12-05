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
pub struct FowLayerConfig {
    pub opacity: f64,
    pub multiplay: f64,
    pub height_wu: f64,
    pub cover: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
}
