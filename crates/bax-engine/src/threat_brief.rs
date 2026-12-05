//! 赛前/部署期敌方专精威胁画像与己方全卡组反制缺口简报。
//!
//! 全部结论严格由内置 `spec-units.json`、`specializations.json` 与 1.3.0 `unit_catalog` 推导，
//! 不读取游戏内存，也不写死脱离目录的拍脑袋标签。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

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

// ---------------------------------------------------------------- 卡组体检与首波 1000 分出兵单（零幻觉白名单校验）

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum DeckHealthStatus {
    Ok,
    Warn,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DeckHealthCheck {
    pub key: String,
    pub label: String,
    pub status: DeckHealthStatus,
    pub count: u32,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CostCurveBucket {
    pub key: String,
    pub label: String,
    pub card_count: u32,
    pub unit_copies: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DeckHealthAudit {
    pub loaded: bool,
    pub score: u32,
    pub checks: Vec<DeckHealthCheck>,
    pub cost_curve: Vec<CostCurveBucket>,
    pub total_copies: u32,
    pub min_opener_cost: i64,
    pub can_fill_1000_budget: bool,
    pub opener_note: String,
}

/// 来自本地 `.dek` 卡组的白名单单位条目（真实 ID、名称、份数、单价及后勤/SEAD 标记）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeckWhitelistCard {
    pub unit_id: u32,
    pub name: String,
    pub count: u32,
    pub cost: i64,
    pub is_logistic: bool,
    pub is_sead: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum OpenerPlanSource {
    Rule,
    Byok,
    ByokFallback,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OpenerAllocation {
    pub unit_id: u32,
    pub unit_name: String,
    pub count: u32,
    pub unit_cost: i64,
    pub subtotal: i64,
    pub objective: String,
    pub role: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OpenerPlan {
    pub source: OpenerPlanSource,
    pub budget: i64,
    pub total_cost: i64,
    pub remaining_budget: i64,
    pub summary: String,
    pub allocations: Vec<OpenerAllocation>,
    pub filtered_hallucinations: u32,
    pub warnings: Vec<String>,
}

/// 外部 BYOK 大模型输出的单条出兵分配，必须经过 `validate_byok_opener_plan` 白名单与预算硬校验。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawByokAllocation {
    pub unit_id: u32,
    #[serde(default = "default_one")]
    pub count: u32,
    #[serde(default)]
    pub objective: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub reason: String,
}

fn default_one() -> u32 {
    1
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawByokPayload {
    #[serde(default)]
    summary: String,
    #[serde(default)]
    allocations: Vec<RawByokAllocation>,
}

fn is_own_recon_unit(u: &UnitSpec) -> bool {
    u.category == 0 || matches!(u.role, 32 | 33 | 70 | 100) || u.optics_ground >= 2000.0
}

fn is_own_supply_unit(card: &DeckWhitelistCard, u: Option<&UnitSpec>) -> bool {
    card.is_logistic || u.is_some_and(|spec| spec.role == 14 || matches!(spec.role, 71 | 72))
}

fn is_own_radar_aa(u: &UnitSpec) -> bool {
    u.is_air_defense_radar || u.role == 15
}

fn is_own_frontline_capture(u: &UnitSpec) -> bool {
    matches!(u.role, 10 | 11 | 12 | 13 | 30 | 31 | 35 | 36)
}

/// 离线 L0 卡组体检：检查 6 项核心编制缺口（侦察/补给/雷达防空/反武直近防/重反甲/SEAD或远炮）、
/// 三档造价曲线（<100 / 100–220 / >220）以及首波 1000 分铺场可行性。
pub fn audit_deck_health(cards: &[DeckWhitelistCard]) -> DeckHealthAudit {
    if cards.is_empty() {
        return DeckHealthAudit {
            loaded: false,
            score: 0,
            checks: Vec::new(),
            cost_curve: Vec::new(),
            total_copies: 0,
            min_opener_cost: 0,
            can_fill_1000_budget: false,
            opener_note: "未读取到本地 .dek 卡组文件".to_owned(),
        };
    }

    let cat = unit_catalog::catalog();
    let mut recon_copies = 0u32;
    let mut supply_copies = 0u32;
    let mut radar_aa_copies = 0u32;
    let mut shorad_copies = 0u32;
    let mut heavy_at_copies = 0u32;
    let mut sead_arty_copies = 0u32;

    let mut cheap_cards = 0u32;
    let mut cheap_copies = 0u32;
    let mut mid_cards = 0u32;
    let mut mid_copies = 0u32;
    let mut heavy_cards = 0u32;
    let mut heavy_copies = 0u32;
    let mut total_copies = 0u32;

    let mut min_recon_cost: Option<i64> = None;
    let mut min_aa_cost: Option<i64> = None;
    let mut min_supply_cost: Option<i64> = None;
    let mut min_line_cost: Option<i64> = None;

    for card in cards {
        if card.count == 0 {
            continue;
        }
        let spec = cat.get(card.unit_id);
        let cost = if card.cost > 0 {
            card.cost
        } else {
            spec.map_or(0, |s| s.cost.round() as i64)
        };
        total_copies = total_copies.saturating_add(card.count);

        if cost < 100 {
            cheap_cards += 1;
            cheap_copies = cheap_copies.saturating_add(card.count);
        } else if cost <= 220 {
            mid_cards += 1;
            mid_copies = mid_copies.saturating_add(card.count);
        } else {
            heavy_cards += 1;
            heavy_copies = heavy_copies.saturating_add(card.count);
        }

        if let Some(u) = spec {
            if is_own_recon_unit(u) {
                recon_copies = recon_copies.saturating_add(card.count);
                if cost > 0 && u.unit_type != 16 {
                    min_recon_cost = Some(min_recon_cost.map_or(cost, |m| m.min(cost)));
                }
            }
            if is_own_radar_aa(u) {
                radar_aa_copies = radar_aa_copies.saturating_add(card.count);
                if cost > 0 {
                    min_aa_cost = Some(min_aa_cost.map_or(cost, |m| m.min(cost)));
                }
            }
            if is_own_shorad_or_manpads(u) {
                shorad_copies = shorad_copies.saturating_add(card.count);
                if cost > 0 {
                    min_aa_cost = Some(min_aa_cost.map_or(cost, |m| m.min(cost)));
                }
            }
            if is_own_heavy_at(u) {
                heavy_at_copies = heavy_at_copies.saturating_add(card.count);
            }
            if card.is_sead || is_own_dedicated_sead_fallback(u) || is_long_artillery(u) {
                sead_arty_copies = sead_arty_copies.saturating_add(card.count);
            }
            if is_own_frontline_capture(u) && cost > 0 {
                min_line_cost = Some(min_line_cost.map_or(cost, |m| m.min(cost)));
            }
        } else if card.is_sead {
            sead_arty_copies = sead_arty_copies.saturating_add(card.count);
        }

        if is_own_supply_unit(card, spec) {
            supply_copies = supply_copies.saturating_add(card.count);
            if cost > 0 {
                min_supply_cost = Some(min_supply_cost.map_or(cost, |m| m.min(cost)));
            }
        }
    }

    let make_check = |key: &str,
                      label: &str,
                      count: u32,
                      good_min: u32,
                      ok_msg: &str,
                      warn_msg: &str,
                      missing_msg: &str| {
        let (status, detail) = if count == 0 {
            (DeckHealthStatus::Missing, missing_msg)
        } else if count < good_min {
            (DeckHealthStatus::Warn, warn_msg)
        } else {
            (DeckHealthStatus::Ok, ok_msg)
        };
        DeckHealthCheck {
            key: key.to_owned(),
            label: label.to_owned(),
            status,
            count,
            detail: detail.to_owned(),
        }
    };

    let checks = vec![
        make_check(
            "recon",
            "侦察视野",
            recon_copies,
            3,
            "前线侦察与反渗透冗余充足",
            "侦察份数偏少，开局一旦战损易陷入视野盲区",
            "缺少侦察单位，前推与防渗透几乎全盲",
        ),
        make_check(
            "supply",
            "补给后勤",
            supply_copies,
            2,
            "前线补给与战损回修链路健全",
            "仅 1 份补给载体，防空/反坦弹药打空后易断档",
            "缺少补给车或补给直升机，持久战与防空续弹困难",
        ),
        make_check(
            "radar_aa",
            "中远程防空雷达",
            radar_aa_copies,
            2,
            "具备中远程防空预警与高空拦截能力",
            "雷达防空偏薄，需严格短开防 SEAD 被单点清空",
            "缺少中远程雷达防空，极易被敌方高空轰炸与滑翔弹压制",
        ),
        make_check(
            "shorad",
            "反武直近防 / 便携防空",
            shorad_copies,
            2,
            "随行近防与便携防空覆盖低空威胁",
            "反武直近防偏少，侧翼与补给线易被低空突袭",
            "缺少近程防空或便携防空，开局武直抢点极难反制",
        ),
        make_check(
            "heavy_at",
            "重反装甲火力",
            heavy_at_copies,
            3,
            "正面与侧翼重反甲厚度达标",
            "重反甲偏少，面对重型主战集群需多打林缘/楼区伏击",
            "缺少重型反装甲单位，正面无法挡住敌方主战推进",
        ),
        make_check(
            "sead_arty",
            "反防空 SEAD / 远程炮兵",
            sead_arty_copies,
            2,
            "具备拆雷达网与反炮压制手段",
            "远程压制/SEAD 手段偏单薄，空袭前需先侦察标定",
            "缺少 SEAD 反辐射或远程火炮，难以撬动敌方重防空阵地",
        ),
    ];

    let core_parts = [min_recon_cost, min_aa_cost, min_line_cost, min_supply_cost];
    let present_parts: Vec<i64> = core_parts.into_iter().flatten().collect();
    let min_opener_cost: i64 = present_parts.iter().sum();
    let has_core_trio =
        min_recon_cost.is_some() && min_aa_cost.is_some() && min_line_cost.is_some();
    let can_fill_1000_budget = has_core_trio && min_opener_cost <= 1000;
    let opener_note = if !has_core_trio {
        "首波缺少「侦察 + 防空 + 抢点主力」三件套，建议补齐基础编制".to_owned()
    } else if min_opener_cost <= 1000 {
        format!(
            "首波 1000 分可行：基础四件套（侦察+防空+主力+补给）最低仅需 {min_opener_cost} 分，余 {} 分可按图补强",
            1000 - min_opener_cost
        )
    } else {
        format!(
            "首波核心单价偏高（最低组合 {min_opener_cost} 分 > 1000 分），建议补充 <100 分轻侦察/廉价占点单位"
        )
    };

    let pillar_score: u32 = checks
        .iter()
        .map(|c| match c.status {
            DeckHealthStatus::Ok => 15,
            DeckHealthStatus::Warn => 8,
            DeckHealthStatus::Missing => 0,
        })
        .sum();
    let score = (pillar_score + if can_fill_1000_budget { 10 } else { 0 }).min(100);

    let cost_curve = vec![
        CostCurveBucket {
            key: "cheap".to_owned(),
            label: "轻廉 (<100)".to_owned(),
            card_count: cheap_cards,
            unit_copies: cheap_copies,
        },
        CostCurveBucket {
            key: "mid".to_owned(),
            label: "中坚 (100–220)".to_owned(),
            card_count: mid_cards,
            unit_copies: mid_copies,
        },
        CostCurveBucket {
            key: "heavy".to_owned(),
            label: "重装 (>220)".to_owned(),
            card_count: heavy_cards,
            unit_copies: heavy_copies,
        },
    ];

    DeckHealthAudit {
        loaded: true,
        score,
        checks,
        cost_curve,
        total_copies,
        min_opener_cost,
        can_fill_1000_budget,
        opener_note,
    }
}

/// 离线 L0 规则引擎：严格仅从己方 `.dek` 白名单挑选首波出兵单（默认预算 1000 分），
/// 依次覆盖侦察眼位 -> 防空保护 -> 占点主力/咽喉伏击 -> 补给后勤 -> 余量机动补强。
pub fn build_rule_based_opener_plan(
    cards: &[DeckWhitelistCard],
    objectives: &[String],
    budget: i64,
) -> OpenerPlan {
    let budget = budget.clamp(200, 3000);
    if cards.is_empty() {
        return OpenerPlan {
            source: OpenerPlanSource::Rule,
            budget,
            total_cost: 0,
            remaining_budget: budget,
            summary: "未读取到本地 .dek 卡组，无法生成首波出兵单。".to_owned(),
            allocations: Vec::new(),
            filtered_hallucinations: 0,
            warnings: vec!["请先在右上角选择或在游戏中保存至少一套本地卡组".to_owned()],
        };
    }

    let cat = unit_catalog::catalog();
    let mut remaining = BTreeMap::<u32, (String, i64, u32, bool)>::new();
    for c in cards {
        if c.count == 0 {
            continue;
        }
        let spec = cat.get(c.unit_id);
        let cost = if c.cost > 0 {
            c.cost
        } else {
            spec.map_or(0, |s| s.cost.round() as i64)
        };
        if cost <= 0 {
            continue;
        }
        let entry = remaining
            .entry(c.unit_id)
            .or_insert_with(|| (c.name.clone(), cost, 0, c.is_logistic));
        entry.2 = entry.2.saturating_add(c.count);
        entry.3 |= c.is_logistic;
    }

    let primary_obj = objectives
        .first()
        .cloned()
        .unwrap_or_else(|| "主控高地点".to_owned());
    let secondary_obj = objectives
        .get(1)
        .cloned()
        .unwrap_or_else(|| primary_obj.clone());

    let mut total_cost = 0i64;
    let mut allocations = Vec::<OpenerAllocation>::new();

    type OpenerScoreFn = dyn Fn(u32, i64, bool, Option<&UnitSpec>) -> Option<i64>;
    let mut pick_one =
        |predicate: &OpenerScoreFn, objective: String, role: &str, reason: &str| -> Option<i64> {
            let mut best: Option<(u32, i64)> = None;
            for (&uid, (_, cost, copies, is_log)) in &remaining {
                if *copies == 0 || total_cost + *cost > budget {
                    continue;
                }
                if let Some(score) = predicate(uid, *cost, *is_log, cat.get(uid))
                    && best.is_none_or(|(_, s)| score > s)
                {
                    best = Some((uid, score));
                }
            }
            let (uid, _) = best?;
            let (name, cost, copies, _) = remaining.get_mut(&uid)?;
            *copies = copies.saturating_sub(1);
            total_cost += *cost;
            if let Some(existing) = allocations
                .iter_mut()
                .find(|a| a.unit_id == uid && a.objective == objective && a.role == role)
            {
                existing.count += 1;
                existing.subtotal += *cost;
            } else {
                allocations.push(OpenerAllocation {
                    unit_id: uid,
                    unit_name: name.clone(),
                    count: 1,
                    unit_cost: *cost,
                    subtotal: *cost,
                    objective,
                    role: role.to_owned(),
                    reason: reason.to_owned(),
                });
            }
            Some(budget - total_cost)
        };

    // 1. 先手侦察（优先低价高隐蔽/轮式侦察）
    pick_one(
        &|_uid, cost, _log, spec| {
            let u = spec?;
            if u.unit_type == 16 || !is_own_recon_unit(u) || cost > 160 {
                return None;
            }
            let speed_bonus = (u.speed_road as i64).min(120);
            Some(400 - cost + speed_bonus + (u.stealth * 40.0) as i64)
        },
        primary_obj.clone(),
        "① 侦察眼位",
        "开局抢占林缘/高地侦察位，优先点亮敌方首波前推纵队",
    );

    // 2. 防空掩护（优先 SHORAD/便携防空反武直，若无则选雷达防空）
    let picked_shorad = pick_one(
        &|_uid, cost, _log, spec| {
            let u = spec?;
            if !is_own_shorad_or_manpads(u) || cost > 260 {
                return None;
            }
            Some(350 - cost + if u.is_air_defense_radar { 40 } else { 0 })
        },
        primary_obj.clone(),
        "② 反斜面防空",
        "随行护航首波主力，防止敌方开局武直抢点收割",
    );
    if picked_shorad.is_none() {
        pick_one(
            &|_uid, cost, _log, spec| {
                let u = spec?;
                if !is_own_radar_aa(u) || cost > 320 {
                    return None;
                }
                Some(360 - cost)
            },
            primary_obj.clone(),
            "② 反斜面防空",
            "落位反斜面短开雷达，建立首波高空预警伞",
        );
    }

    // 3. 首波抢点与咽喉伏击主力（步兵/步战/主力车）
    pick_one(
        &|_uid, cost, _log, spec| {
            let u = spec?;
            if !is_own_frontline_capture(u) || cost > 320 {
                return None;
            }
            // 偏好 90-240 分性价比前线主力
            let sweet = 260 - (cost - 150).abs();
            Some(sweet + (u.speed_road as i64).min(100))
        },
        primary_obj.clone(),
        "③ 抢点/咽喉伏击",
        "卡住主点位及路侧林楼掩体，第一时间建立占点与反甲火力",
    );

    // 4. 次要防线侦察或咽喉卡点
    pick_one(
        &|_uid, cost, _log, spec| {
            let u = spec?;
            if u.unit_type == 16 || !(is_own_recon_unit(u) || is_own_frontline_capture(u)) {
                return None;
            }
            if cost > 240 {
                return None;
            }
            Some(300 - cost + if is_own_recon_unit(u) { 60 } else { 20 })
        },
        secondary_obj.clone(),
        "侧翼侦察/协防",
        "看住次要走廊防止敌方绕后偷点或渗入后排防空",
    );

    // 5. 后勤补给（优先 <=150 分轻快补给车/直升机）
    pick_one(
        &|_uid, cost, is_log, spec| {
            let is_sup = is_log || spec.is_some_and(|u| u.role == 14 || matches!(u.role, 71 | 72));
            if !is_sup || cost > 200 {
                return None;
            }
            Some(280 - cost)
        },
        primary_obj.clone(),
        "② 反斜面补给",
        "置于反斜面安全区，保障防空导弹与反坦步兵持续作战",
    );

    // 6. 用剩余预算补齐中坚防空或主力战力（最多再补 3 次）
    for _ in 0..3 {
        let Some(rem) = pick_one(
            &|_uid, cost, _log, spec| {
                let u = spec?;
                if u.unit_type == 16 {
                    return None;
                }
                if is_own_radar_aa(u) || is_own_heavy_at(u) || is_own_frontline_capture(u) {
                    Some(cost)
                } else {
                    None
                }
            },
            secondary_obj.clone(),
            "主力增援",
            "利用首波剩余预算补强正面火力或区域防空厚度",
        ) else {
            break;
        };
        if rem < 70 {
            break;
        }
    }

    let summary = format!(
        "本地规则引擎已从当前卡组白名单规划首波出兵（共 {} 项，合计 {total_cost}/{budget} 分），优先保障侦察、防空与抢点协同。",
        allocations.len()
    );

    OpenerPlan {
        source: OpenerPlanSource::Rule,
        budget,
        total_cost,
        remaining_budget: budget - total_cost,
        summary,
        allocations,
        filtered_hallucinations: 0,
        warnings: Vec::new(),
    }
}

/// 从 BYOK 模型返回文本中剥离 Markdown 代码围栏并解析结构化出兵 JSON。
pub fn parse_byok_opener_json(raw_text: &str) -> Result<(String, Vec<RawByokAllocation>), String> {
    let trimmed = raw_text.trim();
    let json_slice = if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}'))
        && start < end
    {
        &trimmed[start..=end]
    } else {
        trimmed
    };
    let parsed: RawByokPayload =
        serde_json::from_str(json_slice).map_err(|e| format!("BYOK 返回 JSON 解析失败：{e}"))?;
    Ok((parsed.summary, parsed.allocations))
}

/// 硬性零幻觉后验校验器：
/// 1) 丢弃任何不在己方 `.dek` 白名单里的 `unit_id`；
/// 2) 严格截断份数不超过卡组剩余份数 `card.count`；
/// 3) 强制用本地真实名称与单价覆写，防止模型编造造价或错名；
/// 4) 严格保证总价 `<= budget`；若校验后为空则自动回退本地规则方案。
pub fn validate_byok_opener_plan(
    raw_items: &[RawByokAllocation],
    cards: &[DeckWhitelistCard],
    objectives: &[String],
    budget: i64,
    summary: String,
) -> OpenerPlan {
    let budget = budget.clamp(200, 3000);
    let cat = unit_catalog::catalog();
    let mut whitelist = BTreeMap::<u32, (String, i64, u32)>::new();
    for c in cards {
        if c.count == 0 {
            continue;
        }
        let cost = if c.cost > 0 {
            c.cost
        } else {
            cat.get(c.unit_id).map_or(0, |s| s.cost.round() as i64)
        };
        if cost <= 0 {
            continue;
        }
        let entry = whitelist
            .entry(c.unit_id)
            .or_insert_with(|| (c.name.clone(), cost, 0));
        entry.2 = entry.2.saturating_add(c.count);
    }

    let mut total_cost = 0i64;
    let mut allocations = Vec::new();
    let mut filtered_hallucinations = 0u32;
    let mut warnings = Vec::new();

    for item in raw_items {
        let Some((real_name, real_cost, remaining_copies)) = whitelist.get_mut(&item.unit_id)
        else {
            filtered_hallucinations += 1;
            warnings.push(format!(
                "已拦截模型编造单位 #{}（不在当前 .dek 卡组白名单中）",
                item.unit_id
            ));
            continue;
        };
        if *remaining_copies == 0 {
            filtered_hallucinations += 1;
            warnings.push(format!("已拦截超额出兵：{real_name} 份数已用尽"));
            continue;
        }
        let requested = item.count.max(1);
        let max_affordable = ((budget - total_cost) / *real_cost).max(0) as u32;
        if max_affordable == 0 {
            warnings.push(format!(
                "已截断超出 {budget} 分预算的建议：{real_name} ({real_cost} 分)"
            ));
            continue;
        }
        let accepted = requested.min(*remaining_copies).min(max_affordable);
        if accepted < requested {
            warnings.push(format!(
                "已按卡组余量/预算限额将 {real_name} 从 ×{requested} 裁切为 ×{accepted}"
            ));
        }
        *remaining_copies = remaining_copies.saturating_sub(accepted);
        let subtotal = *real_cost * i64::from(accepted);
        total_cost += subtotal;
        allocations.push(OpenerAllocation {
            unit_id: item.unit_id,
            unit_name: real_name.clone(),
            count: accepted,
            unit_cost: *real_cost,
            subtotal,
            objective: if item.objective.trim().is_empty() {
                objectives
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "主点位".to_owned())
            } else {
                item.objective.trim().to_owned()
            },
            role: if item.role.trim().is_empty() {
                "首波部署".to_owned()
            } else {
                item.role.trim().to_owned()
            },
            reason: if item.reason.trim().is_empty() {
                "按己方白名单与当前地图地形配置".to_owned()
            } else {
                item.reason.trim().to_owned()
            },
        });
    }

    if allocations.is_empty() {
        let mut fallback = build_rule_based_opener_plan(cards, objectives, budget);
        fallback.source = OpenerPlanSource::ByokFallback;
        fallback.filtered_hallucinations = filtered_hallucinations;
        warnings.push("BYOK 模型未给出有效白名单单位，已自动回退本地规则出兵单".to_owned());
        fallback.warnings = warnings;
        return fallback;
    }

    let clean_summary = if summary.trim().is_empty() {
        format!("BYOK 顾问方案已通过白名单与预算硬校验（合计 {total_cost}/{budget} 分）。")
    } else {
        summary.trim().to_owned()
    };

    OpenerPlan {
        source: OpenerPlanSource::Byok,
        budget,
        total_cost,
        remaining_budget: budget - total_cost,
        summary: clean_summary,
        allocations,
        filtered_hallucinations,
        warnings,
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

    fn sample_balanced_deck() -> Vec<DeckWhitelistCard> {
        vec![
            DeckWhitelistCard {
                unit_id: 68, // Scout Snipers (recon, cheap)
                name: "Scout Snipers".into(),
                count: 3,
                cost: 80,
                is_logistic: false,
                is_sead: false,
            },
            DeckWhitelistCard {
                unit_id: 52, // LMTV (supply truck, role 14)
                name: "LMTV".into(),
                count: 2,
                cost: 60,
                is_logistic: true,
                is_sead: false,
            },
            DeckWhitelistCard {
                unit_id: 12, // Pantsir S1 (SHORAD + radar)
                name: "Pantsir S1".into(),
                count: 2,
                cost: 240,
                is_logistic: false,
                is_sead: false,
            },
            DeckWhitelistCard {
                unit_id: 156, // S-300V4 (heavy SAM)
                name: "S-300V4 Antey".into(),
                count: 2,
                cost: 340,
                is_logistic: false,
                is_sead: false,
            },
            DeckWhitelistCard {
                unit_id: 13, // T-14 Armata (heavy tank)
                name: "T-14 Armata".into(),
                count: 3,
                cost: 380,
                is_logistic: false,
                is_sead: false,
            },
            DeckWhitelistCard {
                unit_id: 57, // Mech. Riflemen (line infantry)
                name: "Mech. Riflemen".into(),
                count: 4,
                cost: 70,
                is_logistic: false,
                is_sead: false,
            },
            DeckWhitelistCard {
                unit_id: 11, // HIMARS (long artillery)
                name: "M142 HIMARS".into(),
                count: 2,
                cost: 280,
                is_logistic: false,
                is_sead: false,
            },
        ]
    }

    #[test]
    fn deck_health_audit_scores_balanced_vs_incomplete_decks() {
        let incomplete = vec![DeckWhitelistCard {
            unit_id: 13,
            name: "T-14 Armata".into(),
            count: 2,
            cost: 380,
            is_logistic: false,
            is_sead: false,
        }];
        let bad = audit_deck_health(&incomplete);
        assert!(bad.loaded);
        assert!(!bad.can_fill_1000_budget);
        assert!(bad.score < 30);
        assert!(
            bad.checks
                .iter()
                .any(|c| c.key == "supply" && c.status == DeckHealthStatus::Missing)
        );
        assert!(
            bad.checks
                .iter()
                .any(|c| c.key == "recon" && c.status == DeckHealthStatus::Missing)
        );

        let good_cards = sample_balanced_deck();
        let good = audit_deck_health(&good_cards);
        assert!(good.loaded);
        assert!(good.can_fill_1000_budget);
        assert_eq!(good.score, 100);
        let curve_copies: u32 = good.cost_curve.iter().map(|b| b.unit_copies).sum();
        assert_eq!(curve_copies, good.total_copies);
    }

    #[test]
    fn rule_opener_and_byok_validator_enforce_zero_hallucinations_and_budget_cap() {
        let deck = sample_balanced_deck();
        let objs = vec!["Alpha".to_owned(), "Bravo".to_owned()];

        let rule_plan = build_rule_based_opener_plan(&deck, &objs, 1000);
        assert_eq!(rule_plan.source, OpenerPlanSource::Rule);
        assert!(!rule_plan.allocations.is_empty());
        assert!(rule_plan.total_cost <= 1000);
        assert_eq!(rule_plan.total_cost + rule_plan.remaining_budget, 1000);
        for item in &rule_plan.allocations {
            let src = deck
                .iter()
                .find(|c| c.unit_id == item.unit_id)
                .expect("必须在白名单中");
            assert!(item.count <= src.count);
            assert_eq!(item.unit_cost, src.cost);
        }

        // 模拟 BYOK 输出带 Markdown 代码块 + 编造单位 #999999 + 超量 count=10 + 超预算重坦
        let raw_llm = r#"```json
        {
          "summary": "抢占 Alpha 高地并防武直",
          "allocations": [
            {"unitId": 999999, "count": 2, "objective": "Alpha", "role": "幻觉单位", "reason": "不存在"},
            {"unitId": 68, "count": 10, "objective": "Alpha", "role": "① 侦察眼位", "reason": "卡林缘"},
            {"unitId": 12, "count": 2, "objective": "Alpha", "role": "② 防空", "reason": "护航"},
            {"unitId": 13, "count": 2, "objective": "Bravo", "role": "重坦", "reason": "超预算"}
          ]
        }
        ```"#;
        let (summary, raw_items) = parse_byok_opener_json(raw_llm).expect("解析 JSON");
        let validated = validate_byok_opener_plan(&raw_items, &deck, &objs, 1000, summary);
        assert_eq!(validated.source, OpenerPlanSource::Byok);
        assert_eq!(validated.filtered_hallucinations, 1);
        assert!(validated.total_cost <= 1000);
        assert!(validated.allocations.iter().all(|a| a.unit_id != 999999));
        // #68 最多 3 份（3*80=240），#12 最多 2 份（2*240=480），合计 720，剩下 280 不足以买 380 的 #13
        let snipers = validated
            .allocations
            .iter()
            .find(|a| a.unit_id == 68)
            .expect("保留白名单狙击手");
        assert_eq!(snipers.count, 3);
        assert_eq!(snipers.unit_name, "Scout Snipers");
        assert!(validated.allocations.iter().all(|a| a.unit_id != 13));

        // 全部为幻觉单位时应安全回退本地规则
        let all_fake = vec![RawByokAllocation {
            unit_id: 888888,
            count: 1,
            objective: "Alpha".into(),
            role: "伪造".into(),
            reason: "测试".into(),
        }];
        let fallback = validate_byok_opener_plan(&all_fake, &deck, &objs, 1000, String::new());
        assert_eq!(fallback.source, OpenerPlanSource::ByokFallback);
        assert_eq!(fallback.filtered_hallucinations, 1);
        assert!(!fallback.allocations.is_empty());
        assert!(fallback.total_cost <= 1000);
    }
}
