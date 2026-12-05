//! 赛前/部署期敌方专精威胁画像与己方全卡组反制缺口简报。
//!
//! 全部结论严格由内置 `spec-units.json`、`specializations.json` 与 1.3.0 `unit_catalog` 推导，
//! 不读取游戏内存，也不写死脱离目录的拍脑袋标签。

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::specs;
use crate::unit_catalog::{self, UnitSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ThreatSeverity {
    High,
    Medium,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum CounterCoverage {
    Covered,
    Weak,
    Missing,
    NoDeck,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SpecOption {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SpecThreatSummary {
    pub spec_id: u32,
    pub spec_name: String,
    pub matched_count: u32,
    pub known: bool,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ThreatItem {
    pub key: String,
    pub title: String,
    pub severity: ThreatSeverity,
    pub examples: Vec<String>,
    pub spec_names: Vec<String>,
    pub coverage: CounterCoverage,
    pub own_counter_count: u32,
    pub advice: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ThreatBrief {
    pub enemy_specs: Vec<SpecThreatSummary>,
    pub threats: Vec<ThreatItem>,
    pub counter_gaps: Vec<String>,
    pub warnings: Vec<String>,
    pub own_radar_units: Vec<String>,
    pub own_deck_loaded: bool,
}

/// 返回全部内置专精列表，供前端在无对手历史数据时手动演练组合。
pub fn available_specs() -> Vec<SpecOption> {
    specs::all_specs()
        .into_iter()
        .map(|(id, name)| SpecOption { id, name })
        .collect()
}

fn is_heavy_sam(u: &UnitSpec) -> bool {
    u.role == 15 || u.radar_high_alt >= 6000.0
}

fn is_heavy_armor(u: &UnitSpec) -> bool {
    u.role == 11 && u.front_kin_armor >= 550.0
}

fn is_stealth_or_heavy_air(u: &UnitSpec) -> bool {
    u.unit_type == 16 && (matches!(u.role, 161 | 162) || (u.role == 164 && u.stealth >= 1.25))
}

fn is_attack_heli(u: &UnitSpec) -> bool {
    u.role == 73
}

fn is_long_artillery(u: &UnitSpec) -> bool {
    matches!(u.role, 130 | 132 | 133)
}

fn is_elite_recon(u: &UnitSpec) -> bool {
    matches!(u.role, 33 | 36 | 100) || (u.stealth >= 2.5 && u.optics_ground >= 2000.0)
}

fn is_own_heavy_at(u: &UnitSpec) -> bool {
    (u.role == 11 && u.front_kin_armor >= 500.0)
        || u.role == 35
        || (u.role == 13 && u.category == 2)
        || u.role == 73
        || u.role == 160
}

fn is_own_shorad_or_manpads(u: &UnitSpec) -> bool {
    matches!(u.role, 16 | 34)
}

fn is_own_air_counter(u: &UnitSpec) -> bool {
    u.is_air_defense_radar || u.role == 15 || (u.unit_type == 16 && u.role == 164)
}

/// 仅反辐射/专用对地压制机（`role == 161`）或由卡组挂载明确携载 SEAD 反辐射弹的战机算反重防空空军，
/// 不把纯制空战机（`role == 164`）或常规重轰炸机（`role == 162`）误判为反重防空手段。
fn is_own_dedicated_sead_fallback(u: &UnitSpec) -> bool {
    u.unit_type == 16 && u.role == 161
}

fn is_own_high_optics_recon(u: &UnitSpec) -> bool {
    u.optics_ground >= 2000.0 || matches!(u.role, 32 | 33 | 70 | 100)
}

struct ThreatRule {
    key: &'static str,
    title: &'static str,
    short_tag: &'static str,
    matches_enemy: fn(&UnitSpec) -> bool,
    matches_counter: fn(&UnitSpec) -> bool,
    min_strong_counters: u32,
    high_threshold: usize,
    covered_advice: &'static str,
    weak_advice: &'static str,
    missing_advice: &'static str,
}

const RULES: &[ThreatRule] = &[
    ThreatRule {
        key: "heavy_sam",
        title: "远程重防空网",
        short_tag: "重防空",
        matches_enemy: is_heavy_sam,
        matches_counter: |u| is_long_artillery(u) || is_own_dedicated_sead_fallback(u),
        min_strong_counters: 2,
        high_threshold: 1,
        covered_advice: "优先用反辐射或远程炮兵探明雷达位，避免高价值飞机裸飞入网",
        weak_advice: "己方防空压制手段偏少，空袭前建议先用侦察标定再集火",
        missing_advice: "敌方专精含远程重防空，己方缺少反辐射 SEAD 或远程炮兵压制手段，切忌单机直冲",
    },
    ThreatRule {
        key: "heavy_armor",
        title: "重型装甲突击",
        short_tag: "重甲",
        matches_enemy: is_heavy_armor,
        matches_counter: is_own_heavy_at,
        min_strong_counters: 2,
        high_threshold: 2,
        covered_advice: "守住林缘/楼区反坦阵地，利用侧翼与补给保持反坦火力",
        weak_advice: "己方重反甲卡片偏少，需避免开阔地正面换血，多打伏击",
        missing_advice: "敌方专精含重型主战坦克，己方缺少重反甲单位，正面接战风险极高",
    },
    ThreatRule {
        key: "stealth_air",
        title: "隐身/重型空袭",
        short_tag: "隐身/重空",
        matches_enemy: is_stealth_or_heavy_air,
        matches_counter: is_own_air_counter,
        min_strong_counters: 2,
        high_threshold: 1,
        covered_advice: "防空雷达按波次短开防反辐射，配合高空巡逻截击压缩投弹窗口",
        weak_advice: "己方对空反制卡片偏少，注意保护现役防空平台并及时补给",
        missing_advice: "敌方专精含隐身或战略空军，己方缺少雷达防空与制空战机，预警窗口极短",
    },
    ThreatRule {
        key: "attack_heli",
        title: "武装直升机低空突袭",
        short_tag: "武直",
        matches_enemy: is_attack_heli,
        matches_counter: is_own_shorad_or_manpads,
        min_strong_counters: 2,
        high_threshold: 2,
        covered_advice: "近程防空与便携防空随装甲前推，注意高坡/建筑遮挡死角",
        weak_advice: "己方近程防空偏少，侧翼补给线和孤立载具易遭低空点名",
        missing_advice: "敌方专精含武装直升机，己方缺少近程防空与便携防空掩护",
    },
    ThreatRule {
        key: "long_artillery",
        title: "远程火炮/火箭炮压制",
        short_tag: "远炮/导弹",
        matches_enemy: is_long_artillery,
        matches_counter: is_long_artillery,
        min_strong_counters: 1,
        high_threshold: 2,
        covered_advice: "炮兵与雷达防空开火后立即移位（建议 15–25 秒内），保持反炮压制",
        weak_advice: "己方反炮火力偏弱，防空与步兵阵地切忌久驻不动",
        missing_advice: "敌方专精含远程火炮/火箭炮，己方缺少反炮火力，雷达与补给点须勤换位",
    },
    ThreatRule {
        key: "elite_recon",
        title: "高隐蔽侦察与特战渗透",
        short_tag: "高隐蔽侦察",
        matches_enemy: is_elite_recon,
        matches_counter: is_own_high_optics_recon,
        min_strong_counters: 2,
        high_threshold: 2,
        covered_advice: "用高光学侦察车/步兵清扫侧翼树林，防止后方防空与补给被点亮",
        weak_advice: "己方高光学反侦察不足，推进前先清理关键高地与林区",
        missing_advice: "敌方专精含狙击/特战/无人机侦察，己方缺少高光学反侦察单位",
    },
];

/// 根据敌方已知专精列表与己方卡组单位 ID 列表生成赛前威胁与反制缺口简报（简易入口，每个 ID 计 1 张卡）。
pub fn build_threat_brief(enemy_spec_ids: &[u32], own_unit_ids: &[u32]) -> ThreatBrief {
    let cards: Vec<(u32, u32)> = own_unit_ids.iter().map(|&id| (id, 1)).collect();
    build_threat_brief_detailed(enemy_spec_ids, &cards, 0)
}

/// 完整入口：保留己方同单位多张卡/份数统计，并接收从 1.3.0 挂载选项精确识别出的 SEAD 反辐射战机张数。
pub fn build_threat_brief_detailed(
    enemy_spec_ids: &[u32],
    own_cards: &[(u32, u32)],
    explicit_sead_cards: u32,
) -> ThreatBrief {
    let cat = unit_catalog::catalog();

    // 统计每个敌方专精出现频次（跨多敌方玩家聚合）
    let mut spec_counts = BTreeMap::<u32, u32>::new();
    for &spec_id in enemy_spec_ids {
        *spec_counts.entry(spec_id).or_default() += 1;
    }

    // 保留卡组真实数量（不因同一单位带 2 张卡而去重误判为 Weak）
    let mut own_card_specs: Vec<(&UnitSpec, u32)> = Vec::new();
    let mut own_radar_set = BTreeSet::<String>::new();
    for &(uid, count) in own_cards {
        if count == 0 {
            continue;
        }
        if let Some(spec) = cat.get(uid) {
            own_card_specs.push((spec, count));
            if spec.is_air_defense_radar {
                own_radar_set.insert(spec.name.clone());
            }
        }
    }
    let own_deck_loaded = !own_card_specs.is_empty();
    let own_radar_units: Vec<String> = own_radar_set.into_iter().collect();

    // 按专精拆出对应目录单位，并对未知专精给出明确告警
    let mut spec_units_map = BTreeMap::<u32, Vec<&UnitSpec>>::new();
    let mut warnings = Vec::new();
    for &spec_id in spec_counts.keys() {
        let known = specs::is_known_spec(spec_id);
        let units: Vec<&UnitSpec> = specs::spec_unit_ids(spec_id)
            .into_iter()
            .filter_map(|uid| cat.get(uid))
            .collect();
        if !known || units.is_empty() {
            warnings.push(format!(
                "专精 #{spec_id} 未收录于内置专精单位表，无法自动推导其威胁画像"
            ));
        }
        spec_units_map.insert(spec_id, units);
    }

    let mut enemy_specs = Vec::with_capacity(spec_counts.len());
    for (&spec_id, &matched_count) in &spec_counts {
        let units = spec_units_map
            .get(&spec_id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let known = specs::is_known_spec(spec_id) && !units.is_empty();
        let tags: Vec<String> = RULES
            .iter()
            .filter(|rule| units.iter().any(|u| (rule.matches_enemy)(u)))
            .map(|rule| rule.short_tag.to_owned())
            .collect();
        enemy_specs.push(SpecThreatSummary {
            spec_id,
            spec_name: specs::spec_name(spec_id),
            matched_count,
            known,
            tags,
        });
    }
    enemy_specs.sort_by(|a, b| {
        b.matched_count
            .cmp(&a.matched_count)
            .then_with(|| a.spec_id.cmp(&b.spec_id))
    });

    let mut threats = Vec::new();
    let mut counter_gaps = Vec::new();

    for rule in RULES {
        let mut matched_units = BTreeMap::<u32, &UnitSpec>::new();
        let mut spec_names = Vec::new();
        for (&spec_id, units) in &spec_units_map {
            let mut spec_hit = false;
            for &u in units {
                if (rule.matches_enemy)(u) {
                    matched_units.insert(u.id, u);
                    spec_hit = true;
                }
            }
            if spec_hit {
                spec_names.push(specs::spec_name(spec_id));
            }
        }
        if matched_units.is_empty() {
            continue;
        }
        let mut examples: Vec<&UnitSpec> = matched_units.into_values().collect();
        examples.sort_by(|a, b| b.cost.total_cmp(&a.cost).then_with(|| a.name.cmp(&b.name)));
        let example_names: Vec<String> = examples.iter().take(4).map(|u| u.name.clone()).collect();

        let severity = if examples.len() >= rule.high_threshold || spec_names.len() >= 2 {
            ThreatSeverity::High
        } else {
            ThreatSeverity::Medium
        };

        let mut own_counter_count: u32 = own_card_specs
            .iter()
            .filter(|(u, _)| (rule.matches_counter)(u))
            .map(|(_, count)| *count)
            .sum();
        if rule.key == "heavy_sam" {
            own_counter_count = own_counter_count.saturating_add(explicit_sead_cards);
        }

        let (coverage, advice) = if !own_deck_loaded {
            (CounterCoverage::NoDeck, rule.covered_advice)
        } else if own_counter_count == 0 {
            counter_gaps.push(rule.missing_advice.to_owned());
            (CounterCoverage::Missing, rule.missing_advice)
        } else if own_counter_count < rule.min_strong_counters {
            counter_gaps.push(rule.weak_advice.to_owned());
            (CounterCoverage::Weak, rule.weak_advice)
        } else {
            (CounterCoverage::Covered, rule.covered_advice)
        };

        threats.push(ThreatItem {
            key: rule.key.to_owned(),
            title: rule.title.to_owned(),
            severity,
            examples: example_names,
            spec_names,
            coverage,
            own_counter_count,
            advice: advice.to_owned(),
        });
    }

    // 缺口/高危置前，便于赛前 10 秒速览
    threats.sort_by_key(|t| {
        let cov_rank = match t.coverage {
            CounterCoverage::Missing => 0,
            CounterCoverage::Weak => 1,
            CounterCoverage::NoDeck => 2,
            CounterCoverage::Covered => 3,
        };
        let sev_rank = match t.severity {
            ThreatSeverity::High => 0,
            ThreatSeverity::Medium => 1,
        };
        (cov_rank, sev_rank)
    });

    ThreatBrief {
        enemy_specs,
        threats,
        counter_gaps,
        warnings,
        own_radar_units,
        own_deck_loaded,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_threats_and_counter_gaps_from_real_spec_catalog() {
        // 8 = 近卫坦克旅（重甲/重防空/远炮），5 = 空降部队（隐身空军/武直）
        let brief = build_threat_brief(&[8, 5], &[1, 57]); // 己方仅有 BTR-82 + 机步
        assert!(brief.own_deck_loaded);
        assert_eq!(brief.enemy_specs.len(), 2);
        assert!(brief.threats.iter().any(|t| t.key == "heavy_armor"));
        assert!(brief.threats.iter().any(|t| t.key == "heavy_sam"));
        assert!(
            !brief.counter_gaps.is_empty(),
            "缺少重反甲/防空/远炮时应报出反制缺口"
        );
        assert!(brief.own_radar_units.is_empty());

        // 补齐雷达防空(#12 Pantsir, #156 S-300V4)、远炮(#11 HIMARS)、重坦(#13 T-14)、武直(#46 Ka-52)、狙击(#68)与侦察(#21)
        let covered = build_threat_brief(&[8], &[12, 156, 11, 13, 46, 68, 21]);
        assert_eq!(covered.own_radar_units.len(), 2);
        assert!(
            covered.counter_gaps.len() < brief.counter_gaps.len(),
            "补齐反制单位后缺口应明显减少"
        );
    }

    #[test]
    fn handles_empty_enemy_specs_and_missing_deck_gracefully() {
        let brief = build_threat_brief(&[4], &[]);
        assert!(!brief.own_deck_loaded);
        assert!(brief.counter_gaps.is_empty());
        assert!(
            brief
                .threats
                .iter()
                .all(|t| t.coverage == CounterCoverage::NoDeck)
        );
    }

    #[test]
    fn pure_asf_is_not_counted_as_sead_and_multi_card_counts_are_preserved() {
        // #169 Su-35S 是 role 164 制空机，不携带 SEAD 时不能当作 heavy_sam 反制
        let asf_only = build_threat_brief_detailed(&[8], &[(169, 2)], 0);
        let sam = asf_only
            .threats
            .iter()
            .find(|t| t.key == "heavy_sam")
            .expect("近卫坦克旅应含重防空威胁");
        assert_eq!(sam.coverage, CounterCoverage::Missing);
        assert_eq!(sam.own_counter_count, 0);

        // 明确携带 2 张 SEAD 战机则覆盖重防空
        let with_sead = build_threat_brief_detailed(&[8], &[(169, 2)], 2);
        let sam_cov = with_sead
            .threats
            .iter()
            .find(|t| t.key == "heavy_sam")
            .expect("重防空威胁");
        assert_eq!(sam_cov.coverage, CounterCoverage::Covered);
        assert_eq!(sam_cov.own_counter_count, 2);

        // 同型号主战带 3 份计为 3，不误判 Weak
        let multi_mbt = build_threat_brief_detailed(&[8], &[(13, 3)], 0);
        let armor = multi_mbt
            .threats
            .iter()
            .find(|t| t.key == "heavy_armor")
            .expect("重甲威胁");
        assert_eq!(armor.coverage, CounterCoverage::Covered);
        assert_eq!(armor.own_counter_count, 3);

        // 未知专精必须产生明确告警
        let unknown = build_threat_brief(&[999], &[13]);
        assert!(!unknown.warnings.is_empty());
        assert!(!unknown.enemy_specs[0].known);
    }
}
