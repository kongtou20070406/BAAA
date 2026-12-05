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

const CN_ALIASES: &[(&str, &str)] = &[
    ("铠甲", "pantsir"),
    ("道尔", "tor"),
    ("山毛榉", "buk"),
    ("爱国者", "patriot"),
    ("复仇者", "avenger"),
    ("毒刺", "stinger"),
    ("针式", "igla"),
    ("凯旋", "s400"),
    ("安泰", "s300"),
    ("勇士", "vityaz"),
    ("阿帕奇", "apache"),
    ("长弓", "longbow"),
    ("短吻鳄", "ka52"),
    ("卡52", "ka52"),
    ("蝰蛇", "viper"),
    ("黑鹰", "blackhawk"),
    ("支奴干", "chinook"),
    ("鱼鹰", "osprey"),
    ("小鸟", "littlebird"),
    ("基奥瓦", "kiowa"),
    ("米28", "mi28"),
    ("米24", "mi24"),
    ("米8", "mi8"),
    ("猛禽", "raptor"),
    ("闪电", "f35"),
    ("夜鹰", "nighthawk"),
    ("幽灵", "spirit"),
    ("枪骑兵", "lancer"),
    ("疣猪", "thunderbolt"),
    ("海鹞", "harrier"),
    ("苏57", "su57"),
    ("苏35", "su35"),
    ("苏34", "su34"),
    ("米格31", "mig31"),
    ("图160", "tu160"),
    ("图22", "tu22"),
    ("死神", "reaper"),
    ("全球鹰", "globalhawk"),
    ("海马斯", "himars"),
    ("龙卷风", "smerch"),
    ("冰雹", "grad"),
    ("伊斯坎德尔", "iskander"),
    ("圆点", "tochka"),
    ("帕拉丁", "paladin"),
    ("姆斯塔", "msta"),
    ("郁金香", "tulpan"),
    ("阿玛塔", "armata"),
    ("艾布拉姆斯", "m1a"),
    ("布雷德利", "bradley"),
    ("斯特赖克", "stryker"),
    ("斯崔克", "stryker"),
    ("悍马", "humvee"),
    ("伯克", "arleighburke"),
    ("狙击", "sniper"),
    ("三角洲", "delta"),
    ("游骑兵", "ranger"),
    ("海军陆战队", "marine"),
    ("特战", "spetsnaz"),
    ("特种", "spetsnaz"),
];

fn normalize_ascii_alnum(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn matches_filter(spec: &UnitSpec, filter: &str) -> bool {
    match filter {
        "radar" => spec.is_air_defense_radar,
        "recon" => spec.category == 0 || matches!(spec.role, 32 | 33 | 70 | 100),
        "tank" => spec.role == 11,
        "heli" => spec.unit_type == 8,
        "stealth" => {
            spec.unit_type == 16 && (matches!(spec.role, 161 | 162) || spec.stealth >= 1.25)
        }
        "arty" => matches!(spec.role, 130..=133),
        _ => true,
    }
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
        self.search_filtered(query, None, limit)
    }

    /// 支持按 ID、原名子串、去符号规范化子串（如 S300/F35/T14/Ka52）、高频中文简称及兵种分类筛选查询。
    pub fn search_filtered(
        &self,
        query: &str,
        filter: Option<&str>,
        limit: usize,
    ) -> Vec<&UnitSpec> {
        if limit == 0 {
            return Vec::new();
        }
        let active_filter = filter
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "all");
        let raw_q = query.trim();
        if raw_q.is_empty() {
            let Some(f) = active_filter else {
                return Vec::new();
            };
            let mut list: Vec<&UnitSpec> = self
                .units
                .values()
                .filter(|u| matches_filter(u, f))
                .collect();
            list.sort_by(|a, b| b.cost.total_cmp(&a.cost).then_with(|| a.name.cmp(&b.name)));
            list.truncate(limit);
            return list;
        }

        let q_lower = raw_q.to_ascii_lowercase();
        let q_norm = normalize_ascii_alnum(raw_q);
        let alias_norms: Vec<&str> = CN_ALIASES
            .iter()
            .filter(|(cn, _)| raw_q.contains(*cn))
            .map(|(_, en)| *en)
            .collect();

        let exact_id = q_lower.parse::<u32>().ok();
        let mut out = Vec::new();
        if let Some(id) = exact_id
            && let Some(spec) = self.units.get(&id)
            && active_filter.is_none_or(|f| matches_filter(spec, f))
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
            if let Some(f) = active_filter
                && !matches_filter(spec, f)
            {
                continue;
            }
            let name_lower = spec.name.to_ascii_lowercase();
            let hit = name_lower.contains(&q_lower)
                || (!q_norm.is_empty() && normalize_ascii_alnum(&spec.name).contains(&q_norm))
                || (!alias_norms.is_empty() && {
                    let norm_name = normalize_ascii_alnum(&spec.name);
                    alias_norms.iter().any(|a| norm_name.contains(a))
                });
            if hit {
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

pub fn search_units_filtered(
    query: &str,
    filter: Option<&str>,
    limit: usize,
) -> Vec<&'static UnitSpec> {
    catalog().search_filtered(query, filter, limit)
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

/// 严格对齐 `src/replay/visibility.ts:350-358` 与实机 `FogOfWarUnit_main.cs`：
/// - 地面目标恒用 `optics_ground`；
/// - 直升机目标恒用 `low_alt`；
/// - 固定翼目标若自身处于高空，或观察者自身为高空战机，则统一走 `high_alt`（雷达开启时取与雷达的较大值）。
fn effective_optics(
    observer: &UnitSpec,
    observer_alt: AltitudeBand,
    observer_radar_on: bool,
    target: &UnitSpec,
    target_alt: AltitudeBand,
) -> (f64, bool) {
    let target_is_heli = target.unit_type == 8;
    let observer_is_high_plane = observer.unit_type == 16 && observer_alt == AltitudeBand::HighAlt;
    match target_alt {
        AltitudeBand::Ground => (observer.optics_ground.max(0.0), false),
        AltitudeBand::LowAlt => {
            if !target_is_heli && observer_is_high_plane {
                let passive = observer.optics_high_alt.max(0.0);
                if observer_radar_on && observer.radar_high_alt > passive {
                    (observer.radar_high_alt, true)
                } else {
                    (passive, false)
                }
            } else {
                let passive = observer.optics_low_alt.max(0.0);
                if observer_radar_on && observer.radar_low_alt > passive {
                    (observer.radar_low_alt, true)
                } else {
                    (passive, false)
                }
            }
        }
        AltitudeBand::HighAlt => {
            if target_is_heli {
                let passive = observer.optics_low_alt.max(0.0);
                if observer_radar_on && observer.radar_low_alt > passive {
                    (observer.radar_low_alt, true)
                } else {
                    (passive, false)
                }
            } else {
                let passive = observer.optics_high_alt.max(0.0);
                if observer_radar_on && observer.radar_high_alt > passive {
                    (observer.radar_high_alt, true)
                } else {
                    (passive, false)
                }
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
        effective_optics(observer, obs_alt, query.observer_radar_on, target, tgt_alt);
    let (tgt_optics, tgt_uses_radar) =
        effective_optics(target, tgt_alt, query.target_radar_on, observer, obs_alt);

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
        // 去符号匹配 & 中文简称匹配 & 分类过滤
        assert!(search_units("s300", 10).iter().any(|u| u.id == 156));
        assert!(search_units("f35", 10).iter().any(|u| u.id == 294));
        assert!(search_units("t14", 10).iter().any(|u| u.id == 13));
        assert!(search_units("ka52", 10).iter().any(|u| u.id == 46));
        assert!(search_units("铠甲", 10).iter().any(|u| u.id == 12));
        assert!(search_units("爱国者", 10).iter().any(|u| u.id == 163));
        assert_eq!(search_units_filtered("", Some("radar"), 50).len(), 25);
        assert!(search_units("   ", 5).is_empty());
        assert!(search_units("btr", 0).is_empty());
    }

    #[test]
    fn high_alt_plane_uses_high_alt_optics_against_low_alt_fixed_wing() {
        let f22 = unit_spec(297).expect("F-22");
        let a10 = unit_spec(282).expect("A-10C");
        assert!(f22.optics_high_alt > f22.optics_low_alt);
        let res = compute_mutual_spotting(&SpottingQuery {
            observer_id: f22.id,
            target_id: a10.id,
            observer_altitude: Some(AltitudeBand::HighAlt),
            target_altitude: Some(AltitudeBand::LowAlt),
            observer_radar_on: false,
            target_radar_on: false,
            observer_cover: CoverKind::Open,
            target_cover: CoverKind::Open,
            observer_firing: false,
            target_firing: false,
        })
        .expect("F-22 vs low-alt A-10C");
        assert_eq!(res.observer_effective_optics_m, f22.optics_high_alt);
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
