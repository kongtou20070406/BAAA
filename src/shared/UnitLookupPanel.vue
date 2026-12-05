<script setup lang="ts">
// 1.3.0 全兵种光学/隐蔽/雷达/装甲速查与双向互见距离计算器（100% EAC 安全只读静态目录）。
import { computed, nextTick, onMounted, ref, watch } from "vue";

import type { AltitudeBand } from "./bindings/AltitudeBand";
import type { CoverKind } from "./bindings/CoverKind";
import type { SpottingResult } from "./bindings/SpottingResult";
import type { UnitSpec } from "./bindings/UnitSpec";
import { commands, errorText } from "./engine";

const props = defineProps<{ compact?: boolean; autofocus?: boolean }>();
const emit = defineEmits<{ requestFocus: [] }>();

const searchInput = ref<HTMLInputElement | null>(null);
const query = ref("");
const activeFilter = ref<string>("all");
const results = ref<UnitSpec[]>([]);
const searching = ref(false);
const failure = ref<string | null>(null);

const slotA = ref<UnitSpec | null>(null);
const slotB = ref<UnitSpec | null>(null);
const altA = ref<AltitudeBand | "auto">("auto");
const altB = ref<AltitudeBand | "auto">("auto");
const coverA = ref<CoverKind>("open");
const coverB = ref<CoverKind>("open");
const radarA = ref(true);
const radarB = ref(true);
const firingA = ref(false);
const firingB = ref(false);
const spotting = ref<SpottingResult | null>(null);

const categoryFilters = [
  { key: "all", label: "全部" },
  { key: "radar", label: "防空雷达" },
  { key: "recon", label: "侦察" },
  { key: "tank", label: "主战" },
  { key: "heli", label: "直升机" },
  { key: "stealth", label: "隐身/重空" },
  { key: "arty", label: "火炮/导弹" },
] as const;
const quickQueries = ["S300", "Patriot", "铠甲", "F35", "F22", "狙击", "T14", "阿帕奇"];

let searchSeq = 0;
async function runSearch(text: string, filter: string) {
  const q = text.trim();
  const f = filter === "all" ? null : filter;
  if (!q && !f) {
    results.value = [];
    return;
  }
  const seq = ++searchSeq;
  searching.value = true;
  failure.value = null;
  try {
    const found = await commands.searchUnitSpecs(q, 24, f);
    if (seq === searchSeq) results.value = found;
  } catch (error) {
    if (seq === searchSeq) failure.value = errorText(error);
  } finally {
    if (seq === searchSeq) searching.value = false;
  }
}

watch([query, activeFilter], ([val, f]) => {
  void runSearch(val, f);
});

async function refreshSpotting() {
  if (!slotA.value || !slotB.value) {
    spotting.value = null;
    return;
  }
  try {
    spotting.value = await commands.computeMutualSpotting({
      observerId: slotA.value.id,
      targetId: slotB.value.id,
      observerAltitude: altA.value === "auto" ? null : altA.value,
      targetAltitude: altB.value === "auto" ? null : altB.value,
      observerRadarOn: slotA.value.isAirDefenseRadar && radarA.value,
      targetRadarOn: slotB.value.isAirDefenseRadar && radarB.value,
      observerCover: coverA.value,
      targetCover: coverB.value,
      observerFiring: firingA.value,
      targetFiring: firingB.value,
    });
  } catch (error) {
    failure.value = errorText(error);
  }
}

watch([slotA, slotB, altA, altB, coverA, coverB, radarA, radarB, firingA, firingB], () => {
  void refreshSpotting();
});

function pickA(unit: UnitSpec) {
  slotA.value = unit;
  altA.value = "auto";
  radarA.value = unit.isAirDefenseRadar;
}

function pickB(unit: UnitSpec) {
  slotB.value = unit;
  altB.value = "auto";
  radarB.value = unit.isAirDefenseRadar;
}

function swapSlots() {
  const prevA = slotA.value;
  slotA.value = slotB.value;
  slotB.value = prevA;
  const prevAlt = altA.value;
  altA.value = altB.value;
  altB.value = prevAlt;
  const prevCov = coverA.value;
  coverA.value = coverB.value;
  coverB.value = prevCov;
  const prevRad = radarA.value;
  radarA.value = radarB.value;
  radarB.value = prevRad;
  const prevFire = firingA.value;
  firingA.value = firingB.value;
  firingB.value = prevFire;
}

const activeSpec = computed(() => slotA.value ?? results.value[0] ?? null);

onMounted(async () => {
  if (props.autofocus) {
    await nextTick();
    searchInput.value?.focus();
  }
  // 默认装载一对常用参照：S-300V4 (#156) vs F-22 (#297)，开窗立即可测雷达开/关差异
  try {
    const [a, b] = await Promise.all([commands.getUnitSpec(156), commands.getUnitSpec(297)]);
    if (a) slotA.value = a;
    if (b) slotB.value = b;
  } catch {
    // 忽略预载异常，用户可自行搜索
  }
});
</script>

<template>
  <section class="lookup" :class="{ compact }">
    <div class="search-bar">
      <input
        ref="searchInput"
        v-model="query"
        type="text"
        class="search-input"
        placeholder="搜 1.3.0 兵种：支持 F35/S300/ID 或 铠甲/爱国者/海马斯"
        @mousedown="emit('requestFocus')"
      />
      <button v-if="query || activeFilter !== 'all'" type="button" class="mini" @click="query = ''; activeFilter = 'all'">清</button>
    </div>

    <div class="quick-chips" role="group" aria-label="免打字兵种分类">
      <button
        v-for="cat in categoryFilters"
        :key="cat.key"
        type="button"
        class="chip cat"
        :class="{ active: activeFilter === cat.key }"
        @click="activeFilter = activeFilter === cat.key ? 'all' : cat.key"
      >{{ cat.label }}</button>
    </div>

    <div class="quick-chips">
      <button v-for="q in quickQueries" :key="q" type="button" class="chip" @click="query = q">{{ q }}</button>
    </div>

    <p v-if="failure" class="error">{{ failure }}</p>

    <ul v-if="results.length" class="result-list">
      <li v-for="u in results" :key="u.id" class="result-row">
        <div class="u-main">
          <strong class="u-name">{{ u.name }}</strong>
          <span class="u-id num">#{{ u.id }}</span>
          <span v-if="u.isAirDefenseRadar" class="badge radar">雷达 {{ u.radarLowAlt }}/{{ u.radarHighAlt }}m</span>
          <span class="u-meta num">
            光学 {{ u.opticsGround }}/{{ u.opticsLowAlt }}/{{ u.opticsHighAlt }}m · 隐蔽 {{ u.stealth }}×
            <template v-if="u.frontKinArmor > 0"> · 前甲 {{ u.frontKinArmor }}</template>
            <template v-if="u.cost > 0"> · {{ u.cost }}分</template>
          </span>
        </div>
        <div class="u-actions">
          <button type="button" class="mini" @click="pickA(u)">设 A</button>
          <button type="button" class="mini" @click="pickB(u)">设 B</button>
        </div>
      </li>
    </ul>
    <p v-else-if="query.trim() && !searching" class="hint">未找到匹配的 1.3.0 单位。</p>

    <div v-if="activeSpec && !compact" class="spec-detail">
      <div class="detail-head">
        <strong>{{ activeSpec.name }}</strong>
        <span class="hint num">#{{ activeSpec.id }} · 造价 {{ activeSpec.cost }} · HP {{ activeSpec.hp }}</span>
      </div>
      <div class="spec-grid num">
        <span>对地光学 <b>{{ activeSpec.opticsGround }}m</b></span>
        <span>低空光学 <b>{{ activeSpec.opticsLowAlt }}m</b></span>
        <span>高空光学 <b>{{ activeSpec.opticsHighAlt }}m</b></span>
        <span>隐蔽系数 <b>{{ activeSpec.stealth }}×</b></span>
        <span>雷达低/高 <b>{{ activeSpec.isAirDefenseRadar ? `${activeSpec.radarLowAlt}/${activeSpec.radarHighAlt}m` : '无' }}</b></span>
        <span>前动能甲 <b>{{ activeSpec.frontKinArmor }}</b></span>
        <span>公路/越野 <b>{{ activeSpec.speedRoad }}/{{ activeSpec.speedOffroad }}</b></span>
      </div>
    </div>

    <div class="spotting-box">
      <div class="spot-head">
        <span class="spot-title">双向互见距离（无地形遮挡通视 · UI 米）</span>
        <button type="button" class="mini" :disabled="!slotA || !slotB" @click="swapSlots">A⇄B 互换</button>
      </div>

      <div class="duel-grid">
        <div class="duel-col">
          <div class="slot-name">
            <span class="slot-tag a">A</span>
            <strong>{{ slotA ? slotA.name : '未选择' }}</strong>
          </div>
          <div class="controls">
            <select v-model="altA" class="sel" aria-label="A 高度">
              <option value="auto">高度: 自动</option>
              <option value="ground">地面</option>
              <option value="lowAlt">低空</option>
              <option value="highAlt">高空</option>
            </select>
            <select v-model="coverA" class="sel" aria-label="A 掩体">
              <option value="open">开阔 ×1</option>
              <option value="forest">树林 ×2</option>
              <option value="building">建筑 ×2</option>
            </select>
            <label v-if="slotA?.isAirDefenseRadar" class="chk"><input v-model="radarA" type="checkbox" /> 雷达开</label>
            <label class="chk"><input v-model="firingA" type="checkbox" /> 开火</label>
          </div>
        </div>

        <div class="duel-col">
          <div class="slot-name">
            <span class="slot-tag b">B</span>
            <strong>{{ slotB ? slotB.name : '未选择' }}</strong>
          </div>
          <div class="controls">
            <select v-model="altB" class="sel" aria-label="B 高度">
              <option value="auto">高度: 自动</option>
              <option value="ground">地面</option>
              <option value="lowAlt">低空</option>
              <option value="highAlt">高空</option>
            </select>
            <select v-model="coverB" class="sel" aria-label="B 掩体">
              <option value="open">开阔 ×1</option>
              <option value="forest">树林 ×2</option>
              <option value="building">建筑 ×2</option>
            </select>
            <label v-if="slotB?.isAirDefenseRadar" class="chk"><input v-model="radarB" type="checkbox" /> 雷达开</label>
            <label class="chk"><input v-model="firingB" type="checkbox" /> 开火</label>
          </div>
        </div>
      </div>

      <div v-if="spotting" class="spot-result num">
        <div class="spot-metric">
          <span class="k">A 发现 B</span>
          <strong class="v friend">{{ spotting.observerSpotsTargetM }}m</strong>
          <small v-if="spotting.observerUsesRadar" class="radar-used">雷达生效</small>
        </div>
        <div class="spot-adv" :class="{ good: spotting.advantageM > 0, bad: spotting.advantageM < 0 }">
          <template v-if="spotting.advantageM > 0">A 先敌 +{{ spotting.advantageM }}m</template>
          <template v-else-if="spotting.advantageM < 0">B 先敌 +{{ -spotting.advantageM }}m</template>
          <template v-else>同时互见</template>
        </div>
        <div class="spot-metric right">
          <span class="k">B 发现 A</span>
          <strong class="v foe">{{ spotting.targetSpotsObserverM }}m</strong>
          <small v-if="spotting.targetUsesRadar" class="radar-used">雷达生效</small>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.lookup { display: grid; gap: 8px; font-size: 12px; color: var(--bax-fg); }
.lookup.compact { gap: 6px; font-size: 11px; }
.search-bar { display: flex; gap: 6px; align-items: center; }
.search-input {
  flex: 1;
  min-width: 0;
  padding: 5px 8px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-fg);
  font-size: inherit;
}
.quick-chips { display: flex; flex-wrap: wrap; gap: 4px; }
.chip, .mini {
  padding: 2px 7px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-soft);
  font-size: 11px;
  cursor: pointer;
}
.chip:hover, .mini:hover { color: var(--bax-fg); border-color: var(--bax-accent); }
.chip.cat.active { border-color: var(--bax-accent); color: var(--bax-fg); font-weight: 600; background: color-mix(in srgb, var(--bax-accent) 20%, transparent); }
.lookup.compact .duel-grid { grid-template-columns: 1fr; gap: 6px; }
.result-list {
  list-style: none;
  margin: 0;
  padding: 0;
  max-height: 170px;
  overflow-y: auto;
  display: grid;
  gap: 4px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  padding: 4px;
  background: var(--bax-surface-2);
}
.lookup.compact .result-list { max-height: 130px; }
.result-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 4px 6px;
  border-radius: var(--bax-radius-xs);
  background: color-mix(in srgb, var(--bax-surface) 80%, transparent);
}
.u-main { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 6px; min-width: 0; }
.u-name { color: var(--bax-fg); }
.u-id, .u-meta { color: var(--bax-soft); font-size: 11px; }
.u-actions { display: flex; gap: 4px; flex: none; }
.badge.radar {
  padding: 0 5px;
  border-radius: 3px;
  background: color-mix(in srgb, var(--bax-warn) 22%, transparent);
  color: var(--bax-warn);
  font-size: 10px;
  font-weight: 600;
}
.spec-detail {
  padding: 8px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 6px;
}
.detail-head { display: flex; align-items: baseline; gap: 8px; }
.spec-grid { display: flex; flex-wrap: wrap; gap: 6px 14px; color: var(--bax-soft); }
.spec-grid b { color: var(--bax-fg); }
.spotting-box {
  padding: 8px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 6px;
}
.spot-head { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.spot-title { font-weight: 600; color: var(--bax-soft); font-size: 11px; }
.duel-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
.duel-col { display: grid; gap: 5px; min-width: 0; }
.slot-name { display: flex; align-items: center; gap: 5px; min-width: 0; }
.slot-name strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.slot-tag {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  border-radius: 3px;
  font-size: 10px;
  font-weight: 700;
  flex: none;
}
.slot-tag.a { background: color-mix(in srgb, var(--bax-friend) 25%, transparent); color: var(--bax-friend); }
.slot-tag.b { background: color-mix(in srgb, var(--bax-foe) 25%, transparent); color: var(--bax-foe); }
.controls { display: flex; flex-wrap: wrap; gap: 4px 6px; align-items: center; }
.sel {
  padding: 2px 4px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface);
  color: var(--bax-fg);
  font-size: 11px;
}
.chk { display: inline-flex; align-items: center; gap: 3px; font-size: 11px; color: var(--bax-soft); cursor: pointer; }
.spot-result {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  gap: 6px;
  padding-top: 6px;
  border-top: 1px solid var(--bax-border);
}
.spot-metric { display: flex; flex-direction: column; gap: 1px; }
.spot-metric.right { align-items: flex-end; text-align: right; }
.spot-metric .k { font-size: 10px; color: var(--bax-muted); }
.spot-metric .v { font-size: 15px; font-weight: 700; }
.spot-metric .v.friend { color: var(--bax-friend); }
.spot-metric .v.foe { color: var(--bax-foe); }
.radar-used { font-size: 10px; color: var(--bax-warn); }
.spot-adv {
  padding: 3px 8px;
  border-radius: var(--bax-radius-xs);
  font-weight: 700;
  font-size: 11px;
  background: var(--bax-surface);
  color: var(--bax-fg);
  white-space: nowrap;
}
.spot-adv.good { background: color-mix(in srgb, var(--bax-good) 20%, transparent); color: var(--bax-good); }
.spot-adv.bad { background: color-mix(in srgb, var(--bax-bad) 20%, transparent); color: var(--bax-bad); }
.hint { margin: 0; color: var(--bax-muted); }
.error { margin: 0; color: var(--bax-bad); }
</style>
