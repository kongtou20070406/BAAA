<script setup lang="ts">
// 赛前敌方专精威胁与反制缺口简报 + 己方全 7 类卡组与版本门控冷却速查抽屉。
import { computed, onMounted, ref, watch } from "vue";

import type { DeckHealthAudit } from "./bindings/DeckHealthAudit";
import type { MatchView } from "./bindings/MatchView";
import type { OpenerPlan } from "./bindings/OpenerPlan";
import type { SpecOption } from "./bindings/SpecOption";
import type { ThreatBrief } from "./bindings/ThreatBrief";
import {
  commands,
  errorText,
  useSnapshot,
  type DeckCategory,
  type OpenerAnchorContext,
  type OwnDeckBrief,
  type OwnDeckCardView,
} from "./engine";
import { clock } from "./battle-text";
import { fetchMapIndex, loadMapBrief, matchMapIndexEntry } from "./map-brief";
import { useSetting } from "./settings";

const props = defineProps<{
  match: MatchView | null;
  compact?: boolean;
}>();

const snapshot = useSnapshot();
const byokSetting = useSetting(snapshot, "ui.byokAdvisor");
const mapsBase = `${import.meta.env.BASE_URL}replay-maps`;

const activeTab = ref<"threat" | "opener" | "deck">("threat");
const selectedDeck = ref<string | null>(null);
const manualSpecIds = ref<number[]>([]);
const allSpecs = ref<SpecOption[]>([]);
const categoryFilter = ref<DeckCategory | "all" | "radar">("all");
const deckBrief = ref<OwnDeckBrief | null>(null);
const threatBrief = ref<ThreatBrief | null>(null);
const deckHealth = ref<DeckHealthAudit | null>(null);
const openerPlan = ref<OpenerPlan | null>(null);
const openerBudget = ref<number>(1000);
const openerBusy = ref(false);
const loading = ref(false);
const failure = ref<string | null>(null);

onMounted(async () => {
  try {
    allSpecs.value = await commands.listSpecializations();
  } catch {
    // 非致命
  }
});

function toggleManualSpec(id: number) {
  if (manualSpecIds.value.includes(id)) {
    manualSpecIds.value = manualSpecIds.value.filter(s => s !== id);
  } else if (manualSpecIds.value.length < 4) {
    manualSpecIds.value = [...manualSpecIds.value, id];
  }
}

const categoryLabels: Record<DeckCategory, string> = {
  recon: "侦察",
  infantry: "步兵",
  groundCombatVehicles: "载具",
  support: "支援",
  logistic: "后勤",
  helicopters: "直升机",
  aircrafts: "战机",
};

/** 从当前对局对手资料中自动提取最可能的专精组合（优先最近同国家/最近一局，其次常用专精前两位）。 */
const enemySpecIds = computed<number[]>(() => {
  const m = props.match;
  if (!m) return [];
  const selfTeam = m.selfTeam;
  const enemies = m.players.filter((p) => {
    if (p.isSelf) return false;
    if (p.team === "spectators") return false;
    if (selfTeam && p.team) return p.team !== selfTeam;
    return !m.inferredTeammates.includes(p.id);
  });
  const ids: number[] = [];
  for (const p of enemies) {
    const prof = p.profile;
    if (!prof) continue;
    const picked = prof.lastSpecs.length
      ? prof.lastSpecs.flatMap(s => s.ids)
      : prof.favoriteSpecs.slice(0, 2).flatMap(s => s.ids);
    for (const id of picked) {
      if (id > 0) ids.push(id);
    }
  }
  return ids;
});

const effectiveEnemySpecIds = computed<number[]>(() =>
  enemySpecIds.value.length ? enemySpecIds.value : manualSpecIds.value,
);
const usingManualSpecs = computed(() => enemySpecIds.value.length === 0 && manualSpecIds.value.length > 0);

let loadSeq = 0;
async function refresh() {
  const seq = ++loadSeq;
  loading.value = true;
  failure.value = null;
  try {
    const deckArg = selectedDeck.value;
    const [deck, threat, health] = await Promise.all([
      commands.getOwnDeckBrief(deckArg),
      commands.getThreatBrief(effectiveEnemySpecIds.value, deckArg),
      commands.getDeckHealth(deckArg),
    ]);
    if (seq !== loadSeq) return;
    deckBrief.value = deck;
    threatBrief.value = threat;
    deckHealth.value = health;
    openerPlan.value = null;
    if (!selectedDeck.value && deck.deckName) {
      selectedDeck.value = deck.deckName;
    }
  } catch (error) {
    if (seq === loadSeq) failure.value = errorText(error);
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
}

watch(
  [() => props.match?.matchId, () => props.match?.deck, () => effectiveEnemySpecIds.value.join(","), selectedDeck],
  () => {
    void refresh();
  },
  { immediate: true },
);

watch(() => props.match?.deck, (nextDeck) => {
  if (nextDeck && nextDeck !== selectedDeck.value) {
    selectedDeck.value = nextDeck;
  }
});

const filteredCards = computed<OwnDeckCardView[]>(() => {
  const cards = deckBrief.value?.cards ?? [];
  if (categoryFilter.value === "all") return cards;
  if (categoryFilter.value === "radar") return cards.filter(c => c.isAirDefenseRadar);
  return cards.filter(c => c.category === categoryFilter.value);
});

function coverageText(cov: string): string {
  switch (cov) {
    case "missing": return "缺反制";
    case "weak": return "偏弱";
    case "covered": return "已覆盖";
    default: return "未选卡组";
  }
}

function healthStatusText(status: string): string {
  if (status === "ok") return "达标";
  if (status === "warn") return "偏薄";
  return "缺失";
}

function openerSourceLabel(source: OpenerPlan["source"]): string {
  if (source === "byok") return "BYOK 顾问（白名单零幻觉已校验）";
  if (source === "byokFallback") return "BYOK 回退本地规则";
  return "本地规则引擎（L0 离线）";
}

async function runOpenerPlan() {
  openerBusy.value = true;
  failure.value = null;
  try {
    let objectives: string[] = [];
    let anchors: OpenerAnchorContext[] = [];
    const mapName = props.match?.map ?? null;
    if (mapName) {
      try {
        const index = await fetchMapIndex(mapsBase);
        const entry = matchMapIndexEntry(index, mapName);
        if (entry) {
          const brief = await loadMapBrief(entry.slug, mapsBase);
          objectives = brief.objectives.map(o => o.name);
          anchors = brief.anchors.slice(0, 12).map(a => ({
            objective: a.objectiveName,
            kind: `${a.badge}${a.label}`,
            rationale: a.rationale,
          }));
        }
      } catch {
        // 地图加载失败时仍按卡组与通用点位生成
      }
    }
    openerPlan.value = await commands.generateOpenerPlan({
      deckName: selectedDeck.value,
      mapName,
      objectives,
      anchors,
      enemySpecIds: effectiveEnemySpecIds.value,
      budget: openerBudget.value,
      byok: byokSetting.value,
    });
  } catch (error) {
    failure.value = errorText(error);
  } finally {
    openerBusy.value = false;
  }
}

function groundCooldownText(card: OwnDeckCardView): { text: string; stale: boolean; title: string } | null {
  const g = card.groundCooldown;
  if (!g) return null;
  if (g.source === "exact1221" && g.deathCooldownSecs != null) {
    return {
      text: `阵亡 ${clock(g.deathCooldownSecs)}`,
      stale: false,
      title: `精确匹配 ${g.catalogVersion} 冷却目录`,
    };
  }
  if (g.source === "versionMismatch" && g.referenceSecs != null) {
    return {
      text: `旧版参考 ${clock(g.referenceSecs)}`,
      stale: true,
      title: g.note ?? `目录版本 ${g.catalogVersion} 与当前游戏不一致`,
    };
  }
  return {
    text: "冷却待核",
    stale: true,
    title: g.note ?? "当前游戏版本暂无精确地面/直升机冷却目录",
  };
}
</script>

<template>
  <section class="threat-deck" :class="{ compact }">
    <div class="bar">
      <div class="tabs" role="tablist">
        <button type="button" role="tab" :aria-selected="activeTab === 'threat'" :class="{ active: activeTab === 'threat' }" @click="activeTab = 'threat'">
          敌方专精威胁
          <span v-if="threatBrief?.counterGaps.length" class="dot-bad">{{ threatBrief.counterGaps.length }}</span>
        </button>
        <button type="button" role="tab" :aria-selected="activeTab === 'opener'" :class="{ active: activeTab === 'opener' }" @click="activeTab = 'opener'">
          体检 &amp; 首波出兵
          <span v-if="deckHealth?.loaded" class="cnt num">{{ deckHealth.score }}</span>
        </button>
        <button type="button" role="tab" :aria-selected="activeTab === 'deck'" :class="{ active: activeTab === 'deck' }" @click="activeTab = 'deck'">
          己方全卡组
          <span v-if="deckBrief?.totalCards" class="cnt num">{{ deckBrief.totalCards }}</span>
        </button>
      </div>
      <select
        v-if="deckBrief?.availableDecks.length"
        v-model="selectedDeck"
        class="deck-select"
        aria-label="选择本地卡组"
      >
        <option v-for="d in deckBrief.availableDecks" :key="d" :value="d">{{ d }}</option>
      </select>
    </div>

    <div v-if="deckBrief?.deckSource === 'previewFallback'" class="preview-warn">
      当前未从游戏日志检测到本局所选卡组，正使用本地预览卡组「{{ deckBrief.deckName }}」（可在右上角切换）。
    </div>

    <p v-if="failure" class="error">{{ failure }}</p>
    <p v-else-if="loading && !threatBrief" class="hint">正在解析专精与本地卡组…</p>

    <template v-if="activeTab === 'threat' && threatBrief">
      <div v-if="threatBrief.ownRadarUnits.length" class="sead-strip">
        <strong>己方可开关雷达（防 SEAD 点名）：</strong>
        <span>{{ threatBrief.ownRadarUnits.join(" · ") }}</span>
      </div>

      <div v-if="!enemySpecIds.length && allSpecs.length" class="drill-box">
        <div class="drill-head">
          <span>{{ usingManualSpecs ? '手动演练敌方专精组合（最多选 4 项）：' : '暂无对手历史专精，可手动点选假想敌方专精立即推演反制缺口：' }}</span>
          <button v-if="manualSpecIds.length" type="button" class="mini-clear" @click="manualSpecIds = []">清空</button>
        </div>
        <div class="drill-chips">
          <button
            v-for="sp in allSpecs"
            :key="sp.id"
            type="button"
            class="f-chip"
            :class="{ active: manualSpecIds.includes(sp.id) }"
            @click="toggleManualSpec(sp.id)"
          >{{ sp.name }}</button>
        </div>
      </div>

      <p v-for="w in threatBrief.warnings" :key="w" class="preview-warn">{{ w }}</p>

      <div v-if="!threatBrief.enemySpecs.length" class="hint">
        点选上方假想敌方专精，或等待对局名单与战报历史加载后自动推导威胁画像。
      </div>
      <template v-else>
        <div class="spec-chips">
          <span v-for="s in threatBrief.enemySpecs" :key="s.specId" class="spec-chip">
            <strong>{{ s.specName }}</strong>
            <small v-if="s.matchedCount > 1" class="num">×{{ s.matchedCount }}</small>
            <small v-if="s.tags.length" class="tags">{{ s.tags.slice(0, 3).join("/") }}</small>
          </span>
        </div>

        <ul class="threat-list">
          <li v-for="t in threatBrief.threats" :key="t.key" class="threat-item" :class="[t.coverage, t.severity]">
            <div class="t-head">
              <strong>{{ t.title }}</strong>
              <span class="cov-pill" :class="t.coverage">{{ coverageText(t.coverage) }}</span>
              <span class="t-specs">{{ t.specNames.join(" / ") }}</span>
            </div>
            <div class="t-examples">代表单位：{{ t.examples.join("、") }}</div>
            <div class="t-advice">{{ t.advice }}</div>
          </li>
        </ul>
      </template>
    </template>

    <template v-else-if="activeTab === 'opener'">
      <p v-if="!deckHealth?.loaded" class="hint">
        未读取到本地 .dek 卡组文件，无法执行卡组体检或首波出兵单规划。
      </p>
      <template v-else>
        <div class="health-head">
          <span class="health-score num" :class="{ good: deckHealth.score >= 80, warn: deckHealth.score >= 50 && deckHealth.score < 80, bad: deckHealth.score < 50 }">
            卡组健康度 {{ deckHealth.score }}/100
          </span>
          <span class="hint">{{ deckHealth.openerNote }}</span>
        </div>

        <div class="health-grid">
          <div v-for="c in deckHealth.checks" :key="c.key" class="health-cell" :class="c.status" :title="c.detail">
            <div class="hc-top">
              <strong>{{ c.label }}</strong>
              <span class="cov-pill" :class="c.status === 'ok' ? 'covered' : c.status === 'warn' ? 'weak' : 'missing'">
                {{ healthStatusText(c.status) }} ×{{ c.count }}
              </span>
            </div>
            <div class="hc-detail">{{ c.detail }}</div>
          </div>
        </div>

        <div class="curve-row num">
          <span class="hint">造价曲线：</span>
          <span v-for="b in deckHealth.costCurve" :key="b.key" class="curve-chip">
            {{ b.label }} · <b>{{ b.unitCopies }}</b> 份（{{ b.cardCount }} 卡）
          </span>
        </div>

        <div class="opener-bar">
          <label class="budget-pick">
            <span>首波预算</span>
            <select v-model.number="openerBudget" class="deck-select">
              <option :value="1000">1000 分（排位默认）</option>
              <option :value="1250">1250 分</option>
              <option :value="1500">1500 分</option>
            </select>
          </label>
          <button type="button" class="gen-btn" :disabled="openerBusy" @click="runOpenerPlan">
            {{ openerBusy ? '正在推演…' : byokSetting.enabled ? '生成首波出兵单（BYOK + 白名单校验）' : '生成首波出兵单（本地规则）' }}
          </button>
        </div>

        <div v-if="openerPlan" class="opener-result">
          <div class="opener-meta">
            <span class="cov-pill covered">{{ openerSourceLabel(openerPlan.source) }}</span>
            <span class="num">
              合计 <b>{{ openerPlan.totalCost }}</b> / {{ openerPlan.budget }} 分（余 {{ openerPlan.remainingBudget }} 分）
            </span>
            <span v-if="openerPlan.filteredHallucinations > 0" class="cov-pill weak">
              已拦截 {{ openerPlan.filteredHallucinations }} 条非白名单幻觉
            </span>
          </div>
          <p class="opener-summary">{{ openerPlan.summary }}</p>
          <p v-for="w in openerPlan.warnings" :key="w" class="preview-warn">{{ w }}</p>
          <ul class="card-list">
            <li v-for="(item, idx) in openerPlan.allocations" :key="`${item.unitId}-${idx}`" class="deck-row">
              <div class="c-main">
                <span class="cat-tag">{{ item.role }}</span>
                <strong>{{ item.unitName }}</strong>
                <span class="num hint">×{{ item.count }} · {{ item.unitCost }}分（小计 {{ item.subtotal }}）</span>
                <span class="radar-pill">→ {{ item.objective }}</span>
              </div>
              <div class="c-sub">{{ item.reason }}</div>
            </li>
          </ul>
        </div>
      </template>
    </template>

    <template v-else-if="activeTab === 'deck' && deckBrief">
      <div class="version-note">
        固定翼冷却：1.3.0 精确目录（v{{ deckBrief.airCatalogVersion }}）；地面/直升机冷却按 v{{ deckBrief.groundCooldownCatalogVersion }} 严格版本门控（当前游戏：{{ deckBrief.liveGameVersion ?? '未检测' }}），1.3.x 标「旧版参考/冷却待核」属版本安全保护而非异常。
      </div>

      <div class="cat-filters">
        <button type="button" class="f-chip" :class="{ active: categoryFilter === 'all' }" @click="categoryFilter = 'all'">全部 ({{ deckBrief.totalCards }})</button>
        <button type="button" class="f-chip radar" :class="{ active: categoryFilter === 'radar' }" @click="categoryFilter = 'radar'">仅防空雷达 ({{ deckBrief.radarCardCount }})</button>
        <button
          v-for="(label, key) in categoryLabels"
          :key="key"
          type="button"
          class="f-chip"
          :class="{ active: categoryFilter === key }"
          @click="categoryFilter = key"
        >{{ label }}</button>
      </div>

      <p v-if="!deckBrief.cards.length" class="hint">
        未读取到本地 .dek 卡组文件（需先在游戏中保存卡组）。查找目录：<code>{{ deckBrief.decksDirPath ?? '%USERPROFILE%\\AppData\\LocalLow\\SteelBalalaikaStudio\\BrokenArrow\\Decks' }}</code>
      </p>
      <ul v-else class="card-list">
        <li v-for="(c, idx) in filteredCards" :key="`${c.category}-${c.unitId}-${idx}`" class="deck-row">
          <div class="c-main">
            <span class="cat-tag">{{ categoryLabels[c.category] }}</span>
            <strong>{{ c.name }}</strong>
            <span class="num hint">×{{ c.count }} · {{ c.cost }}分</span>
            <span v-if="c.isAirDefenseRadar" class="radar-pill">雷达 {{ c.radarLowAlt }}/{{ c.radarHighAlt }}m</span>
            <span v-if="c.airLoadout?.nuke" class="nuke-pill">☢ 核挂载</span>
            <span v-if="c.transportName" class="hint">+ {{ c.transportName }} ×{{ c.transportCount }}</span>
          </div>
          <div class="c-sub num">
            <span>光学 {{ c.opticsGround }}/{{ c.opticsLowAlt }}/{{ c.opticsHighAlt }}m · 隐蔽 {{ c.stealth }}×</span>
            <span v-if="c.airLoadout" class="cd exact">
              返场 {{ clock(c.airLoadout.unscathed) }} / 打空 {{ clock(c.airLoadout.outOfAmmo) }} / 阵亡 {{ clock(c.airLoadout.destroyed) }}
            </span>
            <span
              v-else-if="groundCooldownText(c)"
              class="cd"
              :class="{ stale: groundCooldownText(c)!.stale }"
              :title="groundCooldownText(c)!.title"
            >
              {{ groundCooldownText(c)!.text }}
            </span>
          </div>
        </li>
      </ul>
    </template>
  </section>
</template>

<style scoped>
.threat-deck { display: grid; gap: 7px; font-size: 12px; color: var(--bax-fg); }
.threat-deck.compact { gap: 5px; font-size: 11px; }
.bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px; }
.tabs { display: flex; gap: 4px; }
.tabs button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 4px 8px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-soft);
  font-size: inherit;
  cursor: pointer;
}
.tabs button.active { border-color: var(--bax-accent); color: var(--bax-fg); font-weight: 600; }
.dot-bad {
  padding: 0 5px;
  border-radius: 99px;
  background: color-mix(in srgb, var(--bax-bad) 24%, transparent);
  color: var(--bax-bad);
  font-size: 10px;
  font-weight: 700;
}
.cnt { font-size: 11px; color: var(--bax-muted); }
.deck-select {
  max-width: 180px;
  padding: 3px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-fg);
  font-size: 11px;
}
.sead-strip {
  padding: 5px 8px;
  border-radius: var(--bax-radius-xs);
  border-left: 2px solid var(--bax-warn);
  background: color-mix(in srgb, var(--bax-warn) 12%, transparent);
  color: var(--bax-fg);
  font-size: 11px;
}
.spec-chips { display: flex; flex-wrap: wrap; gap: 4px 6px; }
.spec-chip {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  padding: 2px 7px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  font-size: 11px;
}
.spec-chip .tags { color: var(--bax-soft); }
.threat-list, .card-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 5px;
  max-height: 220px;
  overflow-y: auto;
}
.threat-deck.compact .threat-list,
.threat-deck.compact .card-list { max-height: 175px; }
.threat-item {
  padding: 6px 8px;
  border: 1px solid var(--bax-border);
  border-left: 3px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 2px;
}
.threat-item.missing { border-left-color: var(--bax-bad); }
.threat-item.weak { border-left-color: var(--bax-warn); }
.threat-item.covered { border-left-color: var(--bax-good); }
.t-head { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.cov-pill {
  padding: 0 5px;
  border-radius: 3px;
  font-size: 10px;
  font-weight: 700;
}
.cov-pill.missing { background: color-mix(in srgb, var(--bax-bad) 22%, transparent); color: var(--bax-bad); }
.cov-pill.weak { background: color-mix(in srgb, var(--bax-warn) 22%, transparent); color: var(--bax-warn); }
.cov-pill.covered { background: color-mix(in srgb, var(--bax-good) 20%, transparent); color: var(--bax-good); }
.cov-pill.noDeck { background: var(--bax-surface); color: var(--bax-muted); }
.t-specs, .t-examples { font-size: 11px; color: var(--bax-soft); }
.t-advice { font-size: 11px; color: var(--bax-fg); }
.version-note { font-size: 11px; color: var(--bax-muted); }
.cat-filters { display: flex; flex-wrap: wrap; gap: 4px; }
.f-chip {
  padding: 2px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-soft);
  font-size: 11px;
  cursor: pointer;
}
.f-chip.active { border-color: var(--bax-accent); color: var(--bax-fg); font-weight: 600; }
.f-chip.radar.active { border-color: var(--bax-warn); color: var(--bax-warn); }
.deck-row {
  padding: 5px 7px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 2px;
}
.c-main { display: flex; flex-wrap: wrap; align-items: baseline; gap: 5px; }
.cat-tag {
  padding: 0 4px;
  border-radius: 3px;
  background: var(--bax-surface);
  color: var(--bax-soft);
  font-size: 10px;
}
.radar-pill {
  padding: 0 5px;
  border-radius: 3px;
  background: color-mix(in srgb, var(--bax-warn) 22%, transparent);
  color: var(--bax-warn);
  font-size: 10px;
  font-weight: 600;
}
.nuke-pill {
  padding: 0 5px;
  border-radius: 3px;
  background: color-mix(in srgb, var(--bax-bad) 24%, transparent);
  color: var(--bax-bad);
  font-size: 10px;
  font-weight: 700;
}
.c-sub { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 4px 10px; font-size: 11px; color: var(--bax-soft); }
.cd.exact { color: var(--bax-fg); font-weight: 600; }
.cd.stale { color: var(--bax-warn); }
.hint { margin: 0; color: var(--bax-muted); }
.error { margin: 0; color: var(--bax-bad); }
.preview-warn {
  margin: 0;
  padding: 4px 7px;
  border-radius: var(--bax-radius-xs);
  border-left: 2px solid var(--bax-warn);
  background: color-mix(in srgb, var(--bax-warn) 12%, transparent);
  color: var(--bax-soft);
  font-size: 11px;
}
.drill-box {
  padding: 6px 8px;
  border: 1px dashed var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 5px;
}
.drill-head { display: flex; justify-content: space-between; align-items: center; gap: 6px; font-size: 11px; color: var(--bax-soft); }
.drill-chips { display: flex; flex-wrap: wrap; gap: 4px; }
.mini-clear {
  padding: 1px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface);
  color: var(--bax-soft);
  font-size: 10px;
  cursor: pointer;
}
.health-head { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px 10px; }
.health-score {
  padding: 2px 7px;
  border-radius: var(--bax-radius-xs);
  font-weight: 700;
  font-size: 11px;
}
.health-score.good { background: color-mix(in srgb, var(--bax-good) 20%, transparent); color: var(--bax-good); }
.health-score.warn { background: color-mix(in srgb, var(--bax-warn) 22%, transparent); color: var(--bax-warn); }
.health-score.bad { background: color-mix(in srgb, var(--bax-bad) 22%, transparent); color: var(--bax-bad); }
.health-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
  gap: 5px;
}
.threat-deck.compact .health-grid { grid-template-columns: 1fr 1fr; }
.health-cell {
  padding: 5px 7px;
  border: 1px solid var(--bax-border);
  border-left: 3px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 2px;
}
.health-cell.ok { border-left-color: var(--bax-good); }
.health-cell.warn { border-left-color: var(--bax-warn); }
.health-cell.missing { border-left-color: var(--bax-bad); }
.hc-top { display: flex; justify-content: space-between; align-items: center; gap: 4px; font-size: 11px; }
.hc-detail { font-size: 10px; color: var(--bax-soft); }
.curve-row { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; font-size: 11px; }
.curve-chip {
  padding: 2px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-soft);
}
.curve-chip b { color: var(--bax-fg); }
.opener-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px; }
.budget-pick { display: inline-flex; align-items: center; gap: 5px; font-size: 11px; color: var(--bax-soft); }
.gen-btn {
  padding: 4px 10px;
  border: 1px solid var(--bax-accent);
  border-radius: var(--bax-radius-xs);
  background: color-mix(in srgb, var(--bax-accent) 18%, var(--bax-surface-2));
  color: var(--bax-fg);
  font-size: 11px;
  font-weight: 600;
  cursor: pointer;
}
.gen-btn:disabled { opacity: 0.6; cursor: wait; }
.opener-result { display: grid; gap: 5px; }
.opener-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; font-size: 11px; }
.opener-summary { margin: 0; font-size: 11px; color: var(--bax-fg); }
</style>
