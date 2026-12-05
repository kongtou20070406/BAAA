//! 固定翼战机“撤回至战斗群”的等待时间（玩家说的空军 CD），按机型和挂载计算。
//!
//! 规则与数值来自游戏 1.3.0 的单位数据库（`catalog.json` 由 BA-Units 导出的表生成），
//! 51 架战机默认挂载的结果与游戏军械库信息卡上显示的三个时间逐一相同：
//!
//! - 基础 = 60 秒 + 机体与所选挂载的返场修正；
//! - 弹药项 = (Σ 数量 × 单发整备秒数⁵)^(1/5)，机炮弹药的整备秒数是 0；
//! - 毫发无损返场 = 基础；弹药耗尽返场 = 基础 + 弹药项；
//! - 阵亡 = 2.5 ×（基础 + 弹药项）+ 机体与挂载的阵亡修正，与死前打没打弹无关。

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const RETURN_FLOOR: f64 = 60.0;
const DEATH_MULTIPLIER: f64 = 2.5;

#[derive(Debug, Deserialize)]
struct Catalog {
    #[serde(rename = "gameVersion")]
    game_version: String,
    planes: HashMap<String, Plane>,
}

#[derive(Debug, Deserialize)]
struct Plane {
    name: String,
    country: String,
    cost: i64,
    #[serde(rename = "ref")]
    refund: f64,
    res: f64,
    /// 机体自带武器的 Σ 数量 × 整备秒数⁵。
    p5: f64,
    slots: Vec<Slot>,
}

#[derive(Debug, Deserialize)]
struct Slot {
    options: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    id: i64,
    name: String,
    cost: i64,
    #[serde(rename = "ref")]
    refund: f64,
    res: f64,
    p5: f64,
    default: bool,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG
        .get_or_init(|| serde_json::from_str(include_str!("catalog.json")).expect("内置的战机目录"))
}

pub fn game_version() -> &'static str {
    &catalog().game_version
}

/// 一架战机在某套挂载下的造价和三个等待时间（秒）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loadout {
    pub unit_id: i64,
    pub name: String,
    pub country: String,
    pub cost: i64,
    pub unscathed: i64,
    pub out_of_ammo: i64,
    pub destroyed: i64,
    /// 是否核挂载（游戏内冷却 46 分钟 / 2760 秒，一局只可能用一次，不记录 CD）。
    pub nuke: bool,
    /// 所选挂载的名称，按槽位顺序。
    pub options: Vec<String>,
}

impl Loadout {
    /// 活着返场的等待秒数：基础 + 0.5 × 造价 × 损失的血量比例 + 弹药项。
    /// `fired` 为真时弹药项按整套挂载打空算（上限），否则按一弹未发算。
    pub fn returned(&self, lost_hp: f64, fired: bool) -> i64 {
        let repair = (0.5 * self.cost as f64 * lost_hp.clamp(0.0, 1.0)).floor() as i64;
        let ammo = if fired {
            self.out_of_ammo - self.unscathed
        } else {
            0
        };
        self.unscathed + repair + ammo
    }
}

fn build(unit_id: i64, plane: &Plane, chosen: &[&Choice]) -> Loadout {
    let refund = plane.refund + chosen.iter().map(|c| c.refund).sum::<f64>();
    let res = plane.res + chosen.iter().map(|c| c.res).sum::<f64>();
    let p5 = plane.p5 + chosen.iter().map(|c| c.p5).sum::<f64>();
    let base = RETURN_FLOOR + refund;
    let spent = base + if p5 > 0.0 { p5.powf(0.2) } else { 0.0 };
    let unscathed = base.floor() as i64;
    let out_of_ammo = spent.floor() as i64;
    let destroyed = (DEATH_MULTIPLIER * spent + res).floor() as i64;
    let options: Vec<String> = chosen
        .iter()
        .map(|c| label(&c.name))
        .filter(|name| !matches!(name.as_str(), "" | "Empty" | "Default"))
        .collect();
    let nuke = unscathed >= 1000
        || out_of_ammo >= 2400
        || options
            .iter()
            .any(|o| o.to_ascii_lowercase().contains("nuke"));
    Loadout {
        unit_id,
        name: plane.name.clone(),
        country: plane.country.clone(),
        cost: plane.cost + chosen.iter().map(|c| c.cost).sum::<i64>(),
        unscathed,
        out_of_ammo,
        destroyed,
        nuke,
        options,
    }
}

/// 一部分挂载在数据库里只有内部键名（`dlc_3_Custom_Option_4xR37`），去掉前缀后就是可读的写法：
/// 下划线后面跟着数量的是另一种挂载（`1xECM_1xHARM`），其余的是词与词之间的空格（`ECM_pods`）。
fn label(name: &str) -> String {
    let rest = name
        .strip_prefix("dlc_")
        .and_then(|r| r.split_once('_'))
        .filter(|(n, _)| n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(_, r)| r);
    let Some(short) = rest.strip_prefix("Custom_Option_") else {
        return name.to_string();
    };
    let mut out = String::with_capacity(short.len() + 4);
    let mut chars = short.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '_' if chars.peek().is_some_and(char::is_ascii_digit) => out.push_str(" + "),
            '_' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

/// 按挂载选项算一架战机。`option_ids` 里不属于这架飞机的编号被忽略；某个槽位没选时用默认项。
/// 目录里没有这个单位（不是固定翼战机，或游戏更新后新增）时返回 `None`。
pub fn loadout(unit_id: i64, option_ids: &[i64]) -> Option<Loadout> {
    let plane = catalog().planes.get(&unit_id.to_string())?;
    let chosen: Vec<&Choice> = plane
        .slots
        .iter()
        .filter_map(|slot| {
            slot.options
                .iter()
                .find(|c| option_ids.contains(&c.id))
                .or_else(|| slot.options.iter().find(|c| c.default))
        })
        .collect();
    Some(build(unit_id, plane, &chosen))
}

/// 目录里的一架战机：默认挂载的数值，以及所有挂载组合里阵亡等待时间的范围。测试里用来检查整份目录。
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(flatten)]
    pub default: Loadout,
    pub destroyed_min: i64,
    pub destroyed_max: i64,
}

#[cfg(test)]
/// 全部战机，按国家、名称排序。对手的挂载在对局中看不到，界面用默认值并给出范围。
pub fn entries() -> Vec<Entry> {
    let mut out: Vec<Entry> = catalog()
        .planes
        .iter()
        .filter_map(|(id, plane)| {
            let unit_id: i64 = id.parse().ok()?;
            let default = loadout(unit_id, &[])?;
            // 槽位不多（最多四五个，每个几项），直接把所有组合算一遍。
            let slots: Vec<&Slot> = plane
                .slots
                .iter()
                .filter(|s| !s.options.is_empty())
                .collect();
            let mut pick = vec![0usize; slots.len()];
            let (mut low, mut high) = (default.destroyed, default.destroyed);
            loop {
                let chosen: Vec<&Choice> = slots
                    .iter()
                    .zip(&pick)
                    .map(|(s, &i)| &s.options[i])
                    .collect();
                let destroyed = build(unit_id, plane, &chosen).destroyed;
                low = low.min(destroyed);
                high = high.max(destroyed);
                let Some(next) = (0..slots.len()).find(|&k| pick[k] + 1 < slots[k].options.len())
                else {
                    break;
                };
                pick[next] += 1;
                pick[..next].fill(0);
            }
            Some(Entry {
                destroyed_min: low,
                destroyed_max: high,
                default,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        (&a.default.country, &a.default.name).cmp(&(&b.default.country, &b.default.name))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(name: &str) -> (i64, i64, i64, i64) {
        let entry = entries()
            .into_iter()
            .find(|e| e.default.name == name)
            .unwrap_or_else(|| panic!("目录里没有 {name}"));
        let l = entry.default;
        (l.cost, l.unscathed, l.out_of_ammo, l.destroyed)
    }

    /// 2026-12-02 在游戏 1.3.0.1 军械库信息卡上读到的值（默认挂载）。
    #[test]
    fn default_loadouts_match_the_values_shown_in_the_arsenal() {
        assert_eq!(times("MiG-35"), (355, 60, 374, 935));
        assert_eq!(times("Su-35S"), (360, 60, 263, 658));
        assert_eq!(times("F-15E Strike Eagle"), (465, 60, 568, 1421));
        assert_eq!(times("F-22 Raptor"), (345, 60, 236, 590));
        assert_eq!(times("B-1B Lancer"), (900, 60, 862, 2156));
        assert_eq!(times("L-39 Albatros"), (90, 60, 153, 382));
        // 运输机没有弹药，返场和阵亡各有固定的修正。
        assert_eq!(times("IL-76MD"), (140, 260, 260, 850));
        assert_eq!(times("AC-130"), (150, 310, 410, 1026));
        // 核挂载：阵亡修正把两个时间拉到同一个上限。
        assert_eq!(times("MiG-31K (S)"), (1500, 1460, 2760, 2760));
        assert_eq!(times("B-2 Spirit"), (1400, 2060, 2760, 2760));
    }

    #[test]
    fn the_catalog_covers_every_fixed_wing_aircraft() {
        let all = entries();
        assert_eq!(all.len(), 51);
        assert!(
            all.iter().all(|e| e.destroyed_min <= e.default.destroyed
                && e.default.destroyed <= e.destroyed_max)
        );
        assert!(!game_version().is_empty());
    }

    #[test]
    fn the_loadout_changes_the_delays() {
        // 这套卡组里的 MiG-31BM（单位 315）：四个槽位各选了一项。
        let default = loadout(315, &[]).expect("MiG-31BM");
        let picked = loadout(315, &[1381, 1366, 3089, 1371]).expect("MiG-31BM");
        assert_eq!(default.unscathed, 60);
        assert_eq!(picked.unscathed, 60);
        // 外侧挂点选的是“空”，不列出来。
        assert_eq!(picked.options, ["4xKAB1500", "2xR27ET", "ECM pods"]);
        assert_eq!(label("dlc_3_Custom_Option_4xR37"), "4xR37");
        assert_eq!(label("Custom_Option_1xECM_1xHARM"), "1xECM + 1xHARM");
        assert_eq!(label("Custom_Option_Designation_pod"), "Designation pod");
        assert_eq!(label("2x AGM-88 HARM"), "2x AGM-88 HARM");
        // 空挂点不算一项挂载。
        assert!(entries().iter().all(|e| {
            e.default
                .options
                .iter()
                .all(|o| o != "Empty" && o != "Default" && !o.contains("Custom_Option"))
        }));
        assert_ne!(
            (picked.cost, picked.destroyed),
            (default.cost, default.destroyed)
        );
        // 阵亡恒为打空返场的 2.5 倍（没有阵亡修正的机型）。
        assert!((picked.destroyed as f64 - 2.5 * picked.out_of_ammo as f64).abs() <= 2.5);
        // 不认识的选项编号不影响结果；不是战机的单位没有结果。
        assert_eq!(loadout(315, &[999_999]), Some(default));
        assert_eq!(loadout(1, &[]), None);
    }

    #[test]
    fn nuclear_loadouts_are_identified_precisely_without_false_positives() {
        // 4 个核挂载：B-1B B61、B-2 B61、Tu-160 Kh-102、MiG-31K (S)
        assert!(loadout(293, &[1026]).expect("B-1B Nuke").nuke);
        assert!(loadout(299, &[1083]).expect("B-2 Nuke").nuke);
        assert!(loadout(317, &[1740]).expect("Tu-160 Nuke").nuke);
        assert!(loadout(702, &[]).expect("MiG-31K (S)").nuke);
        // Tu-95 常规巡航弹阵亡 CD > 2400s，但不是核挂载
        assert!(!loadout(331, &[3095, 3096]).expect("Tu-95").nuke);
        // 常规 B-1B / B-2 / Tu-160 挂载不是核挂载
        assert!(!loadout(293, &[1024]).expect("B-1B JASSM").nuke);
        assert!(!loadout(299, &[1082]).expect("B-2 JASSM").nuke);
        assert!(!loadout(317, &[1398]).expect("Tu-160 Kh101").nuke);
    }
}
