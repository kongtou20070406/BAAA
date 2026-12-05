<script setup lang="ts">
// 地图战术速查卡：读取内置 22 张地图的排位点位布局、同向 2D 简报部署底图（地形起伏+林地/道路/水体+三类战术锚点①②③）、
// 高程起伏、点位间距离与显式标注「地图边缘估算下界」的各兵种到点 ETA。
import { computed, onMounted, ref, shallowRef, watch } from "vue";

import {
  fetchMapIndex,
  formatEta,
  loadMapBrief,
  matchMapIndexEntry,
  resolveBriefPerspective,
  TERRAIN_CLASS,
  type AnchorKind,
  type MapBrief,
  type MapBriefLayout,
  type MapIndexItem,
  type ObjectiveAnchor,
  type PerspectiveSide,
} from "./map-brief";
import { errorText } from "./engine";
import type { BattleStatus } from "./battle";
import type { Team } from "./bindings/Team";
import { buildDynamicHotspots, objectiveOwnership, type DynamicHotspot, type HotspotPhase } from "./dynamic-hotspots";

const props = defineProps<{
  mapName?: string | null;
  selfTeam?: Team | null;
  hudActive?: boolean;
  liveLayout?: MapBriefLayout;
  battle?: BattleStatus | null;
  compact?: boolean;
}>();

const mapsBase = `${import.meta.env.BASE_URL}replay-maps`;
const index = ref<MapIndexItem[]>([]);
const selectedSlug = ref<string>("");
const matchedSlug = ref<string | null>(null);
const manualOverride = ref(false);
const brief = shallowRef<MapBrief | null>(null);
const loading = ref(false);
const failure = ref<string | null>(null);
const canvasRef = ref<HTMLCanvasElement | null>(null);

const sides = { alpha: "Alpha", bravo: "Bravo" } as const;
const phases = [
  { phase: 1, label: "第一阶段", remaining: 900 },
  { phase: 2, label: "第二阶段", remaining: 450 },
  { phase: 3, label: "第三阶段", remaining: 120 },
] as const;
const manualPhase = ref<HotspotPhase>(1);
const manualSide = ref<PerspectiveSide | null>(null);
const flipped = ref(false);
const perspective = computed(() => resolveBriefPerspective(
  isLiveMatchMap.value ? props.selfTeam : null, manualSide.value, flipped.value,
));
const priorBadge = computed(() => perspective.value.isEnemy ? "敌方可能眼位·防空" : "高分先验");
const showPriors = ref(true);
const selectedObjectiveUid = ref<number | null>(null);
const selectedAnchorId = ref<string | null>(null);
const visibleKinds = ref<Record<AnchorKind, boolean>>({
  recon: true,
  sam_supply: true,
  ambush: true,
});

const isLiveMatchMap = computed(() => matchedSlug.value != null && selectedSlug.value === matchedSlug.value);
const useLivePhase = computed(() => isLiveMatchMap.value && !!props.hudActive);
const liveBattle = computed(() => useLivePhase.value ? props.battle : null);
const selectedLayout = computed(() => useLivePhase.value ? props.liveLayout ?? "matchmaking" : "matchmaking");
const showDynamic = ref(true);
const knownTeam = computed(() => props.selfTeam === "alpha" || props.selfTeam === "bravo");
const ownership = computed(() => brief.value && knownTeam.value
  ? objectiveOwnership(brief.value, liveBattle.value, perspective.value.isEnemy) : {});
const dynamicHotspots = computed(() => {
  const b = brief.value;
  if (!b) return [];
  const battle = liveBattle.value;
  const preview = useLivePhase.value ? undefined : phases.find(p => p.phase === manualPhase.value);
  const phase = battle?.phase ?? preview?.phase ?? 1;
  const { perspectiveSide, isEnemy } = perspective.value;
  const own = knownTeam.value ? (isEnemy ? battle?.enemy : battle?.own) : undefined;
  const enemy = knownTeam.value ? (isEnemy ? battle?.own : battle?.enemy) : undefined;
  return buildDynamicHotspots({
    brief: b, phase, phaseRemainingSecs: battle?.phaseRemainingSecs ?? preview?.remaining ?? null,
    perspectiveSide, enemySide: perspectiveSide === "alpha" ? "bravo" : "alpha",
    objectiveStates: preview ? Object.fromEntries(b.objectives.map(o => [o.uid, "neutral"])) : ownership.value,
    ownConquest: own?.conquest, enemyConquest: enemy?.conquest,
    ownZones: own?.zones, enemyZones: enemy?.zones,
  }).filter(h => {
    const filter = h.kind === "enemy_recon" || h.kind === "own_recon" ? "recon" : "sam_supply";
    return (h.kind === "capture_priority" || visibleKinds.value[filter]) &&
      (selectedObjectiveUid.value == null || selectedObjectiveUid.value === h.objectiveUid);
  });
});
const dynamicBadges = { own_recon: "侦", own_aa: "防", enemy_recon: "疑侦", enemy_aa: "疑防", capture_priority: "占" };

function hotspotTitle(h: DynamicHotspot) {
  const name = brief.value?.objectives.find(o => o.uid === h.objectiveUid)?.name;
  const eta = h.etaSecs == null ? undefined : `约 ${h.etaSecs}s`;
  const swing = h.starSwing == null || h.starSwing === 1 ? undefined : `预计净增 ${h.starSwing} 星`;
  return [h.label, h.kind === "capture_priority" ? name : undefined, h.tag, eta, swing].filter(Boolean).join(" · ");
}

function hotspotStyle(x: number, z: number) {
  const { xmin, xmax, zmin, zmax } = brief.value!.bounds;
  return { left: `${100 * (x - xmin) / (xmax - xmin)}%`, top: `${100 * (z - zmin) / (zmax - zmin)}%` };
}

const displayedAnchors = computed<ObjectiveAnchor[]>(() => {
  const b = brief.value;
  if (!b) return [];
  const anchors = showPriors.value ? [...b.priorsBySide[perspective.value.perspectiveSide], ...b.anchors] : b.anchors;
  return anchors.filter((a) => {
    if (!visibleKinds.value[a.kind]) return false;
    if (selectedObjectiveUid.value != null && a.objectiveUid !== selectedObjectiveUid.value) return false;
    return true;
  });
});

function selectSide(side: PerspectiveSide | null) {
  manualSide.value = side;
  flipped.value = false;
}

function toggleEnemyView() {
  const currentSide = isLiveMatchMap.value ? props.selfTeam : null;
  if (currentSide === "alpha" || currentSide === "bravo") {
    const wasEnemy = perspective.value.isEnemy;
    manualSide.value = null;
    flipped.value = !wasEnemy;
  } else {
    flipped.value = !flipped.value;
  }
}

function pinTitle(anchor: ObjectiveAnchor) {
  const source = anchor.priorScore != null ? `${priorBadge.value} · ` : "";
  return `${source}${anchor.objectiveName} ${anchor.label} · ${anchor.rationale}`;
}

const activeAnchor = computed<ObjectiveAnchor | null>(() => {
  const list = displayedAnchors.value;
  if (!list.length) return null;
  if (selectedAnchorId.value) {
    const found = list.find(a => a.id === selectedAnchorId.value);
    if (found) return found;
  }
  return list[0];
});

function toggleKind(kind: AnchorKind) {
  visibleKinds.value = { ...visibleKinds.value, [kind]: !visibleKinds.value[kind] };
}

function selectObjective(uid: number | null) {
  selectedObjectiveUid.value = selectedObjectiveUid.value === uid ? null : uid;
  if (selectedObjectiveUid.value != null) {
    const first = displayedAnchors.value[0];
    selectedAnchorId.value = first?.id ?? null;
  }
}

function selectAnchor(anchor: ObjectiveAnchor) {
  selectedAnchorId.value = anchor.id;
}

function outlinePointsAttr(outlineNorm: [number, number][]): string {
  return outlineNorm.map(([nx, nz]) => `${(nx * 100).toFixed(2)},${(nz * 100).toFixed(2)}`).join(" ");
}

function drawMiniMap() {
  const canvas = canvasRef.value;
  const grid = brief.value?.miniMap;
  if (!canvas || !grid) return;
  const { cols, rows, elevNorm, cover } = grid;
  canvas.width = cols;
  canvas.height = rows;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const img = ctx.createImageData(cols, rows);
  const data = img.data;
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const i = r * cols + c;
      const e = elevNorm[i] ?? 0.5;
      // 简明西北光照微浮雕（与 3D 简报图视觉方向一致）
      const eL = c > 0 ? (elevNorm[i - 1] ?? e) : e;
      const eT = r > 0 ? (elevNorm[i - cols] ?? e) : e;
      const shade = Math.max(-0.22, Math.min(0.22, ((e - eL) + (e - eT)) * 1.4));
      const cls = cover[i] ?? TERRAIN_CLASS.open;

      let red: number;
      let green: number;
      let blue: number;
      if (cls === TERRAIN_CLASS.water) {
        red = 30;
        green = 56;
        blue = 84;
      } else if (cls === TERRAIN_CLASS.road || cls === TERRAIN_CLASS.runway) {
        red = 158;
        green = 142;
        blue = 112;
      } else if (cls === TERRAIN_CLASS.built) {
        red = 122;
        green = 112;
        blue = 104;
      } else if (cls === TERRAIN_CLASS.forest) {
        red = 50 + e * 26;
        green = 84 + e * 34;
        blue = 56 + e * 18;
      } else {
        // 平地/高地：低处偏暗灰绿，高处偏明亮卡其，直观区分制高点
        red = 74 + e * 56;
        green = 82 + e * 52;
        blue = 68 + e * 34;
      }

      const mul = cls === TERRAIN_CLASS.water ? 1 : 1 + shade;
      const o = i * 4;
      data[o] = Math.max(0, Math.min(255, Math.round(red * mul)));
      data[o + 1] = Math.max(0, Math.min(255, Math.round(green * mul)));
      data[o + 2] = Math.max(0, Math.min(255, Math.round(blue * mul)));
      data[o + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
}

async function loadSelected(slug: string, layout: MapBriefLayout, isCurrent: () => boolean) {
  brief.value = null;
  selectedObjectiveUid.value = null;
  selectedAnchorId.value = null;
  loading.value = Boolean(slug);
  failure.value = null;
  if (!slug) return;
  try {
    const loaded = await loadMapBrief(slug, mapsBase, layout);
    if (isCurrent()) brief.value = loaded;
  } catch (error) {
    if (isCurrent()) failure.value = errorText(error);
  } finally {
    if (isCurrent()) loading.value = false;
  }
}

function syncFromProp(force = false) {
  if (!index.value.length) return;
  const matched = matchMapIndexEntry(index.value, props.mapName);
  matchedSlug.value = matched?.slug ?? null;
  if (matched && (force || !manualOverride.value)) {
    selectedSlug.value = matched.slug;
  } else if (!selectedSlug.value) {
    selectedSlug.value = index.value[0].slug;
  }
}

function onSelectMap() {
  manualOverride.value = matchedSlug.value != null && selectedSlug.value !== matchedSlug.value;
}

function snapToLiveMap() {
  if (!matchedSlug.value) return;
  manualOverride.value = false;
  selectedSlug.value = matchedSlug.value;
}

onMounted(async () => {
  try {
    index.value = await fetchMapIndex(mapsBase);
    syncFromProp(true);
  } catch (error) {
    failure.value = errorText(error);
  }
});

watch(() => props.mapName, () => {
  manualOverride.value = false;
  syncFromProp(true);
});
watch([selectedSlug, selectedLayout], ([slug, layout], _, onCleanup) => {
  let current = true;
  onCleanup(() => { current = false; });
  void loadSelected(slug, layout, () => current);
});
watch(() => perspective.value.perspectiveSide, () => { selectedAnchorId.value = null; });
watch([brief, canvasRef], drawMiniMap, { flush: "post" });
</script>

<template>
  <section class="map-brief" :class="{ compact }">
    <div class="head-row">
      <select v-model="selectedSlug" class="map-select" aria-label="选择地图" @change="onSelectMap">
        <option v-for="m in index" :key="m.slug" :value="m.slug">{{ m.scene }}</option>
      </select>
      <span v-if="isLiveMatchMap" class="mode-pill live">已锁定当前对局</span>
      <span v-else class="mode-pill browse">手动浏览</span>
      <button v-if="matchedSlug && !isLiveMatchMap" type="button" class="snap-btn" @click="snapToLiveMap">回当前图</button>
      <template v-if="brief">
        <span class="meta num">{{ brief.sizeKm[0] }}×{{ brief.sizeKm[1] }} km</span>
        <span class="meta">{{ brief.layoutName }}</span>
        <span v-if="brief.elevationSummary" class="meta num">
          高差 {{ brief.elevationSummary.spanM }}m
        </span>
      </template>
    </div>

    <p v-if="failure" class="error">{{ failure }}</p>
    <p v-else-if="loading" class="hint">正在读取地图点位、地形高程与地物覆盖…</p>

    <template v-else-if="brief">
      <div class="disclaimer">{{ brief.etaDisclaimer }}</div>
      <div class="perspective-bar" role="group" aria-label="部署视角">
        <span class="meta">部署视角</span>
        <button type="button" class="f-pill" :class="{ active: manualSide === null && !flipped }"
          :aria-pressed="manualSide === null && !flipped" @click="selectSide(null)">自动</button>
        <button v-for="(name, side) in sides" :key="side" type="button" class="f-pill"
          :class="{ active: perspective.perspectiveSide === side }"
          :aria-pressed="perspective.perspectiveSide === side" @click="selectSide(side)">{{ name }}</button>
        <button type="button" class="f-pill enemy-view" :class="{ active: perspective.isEnemy }"
          :aria-pressed="perspective.isEnemy" @click="toggleEnemyView">敌方视角</button>
        <span v-if="isLiveMatchMap && (selfTeam === 'alpha' || selfTeam === 'bravo')" class="meta">本局我方 {{ sides[selfTeam] }}</span>
        <span v-else class="meta">我方阵营未知</span>
      </div>
      <div class="perspective-bar" role="group" aria-label="战术阶段">
        <button type="button" class="f-pill" :class="{ active: showDynamic }" :aria-pressed="showDynamic"
          @click="showDynamic = true">阶段建议</button>
        <button type="button" class="f-pill" :class="{ active: !showDynamic }" :aria-pressed="!showDynamic"
          @click="showDynamic = false">固定点位</button>
        <template v-if="showDynamic">
          <span v-if="useLivePhase" class="meta">
            {{ liveBattle ? `自动 · 第 ${liveBattle.phase} 阶段 · 剩余 ${formatEta(liveBattle.phaseRemainingSecs)}` : "等待战况 HUD · 开局预览" }}
            <template v-if="liveBattle && brief.objectives.some(o => !ownership[o.uid])"> · 部分点位归属待确认</template>
          </span>
          <template v-else>
            <button v-for="{ phase, label } in phases" :key="phase" type="button" class="f-pill"
              :class="{ active: manualPhase === phase }" :aria-pressed="manualPhase === phase"
              @click="manualPhase = phase">{{ label }}</button>
            <span class="meta">全中立预演 · 剩余 {{ formatEta(phases.find(p => p.phase === manualPhase)?.remaining ?? 900) }}</span>
          </template>
        </template>
      </div>

      <!-- 同向 2D 简报部署底图 + 三类编号战术锚点（① 侦察眼位 / ② 反斜面防空补给 / ③ 路网咽喉伏击） -->
      <div class="deploy-layout">
        <div class="minimap-panel">
          <div class="minimap-bar">
            <span class="compass">N ↑ 同向简报图</span>
            <div class="kind-toggles">
              <button v-if="!showDynamic" type="button" class="k-btn prior-layer" :class="{ off: !showPriors, enemy: perspective.isEnemy }"
                :aria-pressed="showPriors" title="显示或隐藏高分对局的侦察与防空落位先验" @click="showPriors = !showPriors">{{ priorBadge }}</button>
              <button type="button" class="k-btn recon" :class="{ off: !visibleKinds.recon }" @click="toggleKind('recon')">① 侦察</button>
              <button type="button" class="k-btn sam" :class="{ off: !visibleKinds.sam_supply }" @click="toggleKind('sam_supply')">② 防空/补给</button>
              <button v-if="!showDynamic" type="button" class="k-btn ambush" :class="{ off: !visibleKinds.ambush }" @click="toggleKind('ambush')">③ 伏击</button>
            </div>
          </div>

          <div class="minimap-stage" :style="{ aspectRatio: `${brief.sizeKm[0]} / ${brief.sizeKm[1]}` }">
            <canvas ref="canvasRef" class="minimap-canvas" />
            <svg class="minimap-svg" viewBox="0 0 100 100" preserveAspectRatio="none">
              <g v-for="o in brief.objectives" :key="o.uid" class="svg-obj"
                :class="[showDynamic ? ownership[o.uid] : undefined, { selected: selectedObjectiveUid === o.uid }]" @click="selectObjective(o.uid)">
                <polygon
                  v-if="o.outlineNorm.length >= 3"
                  :points="outlinePointsAttr(o.outlineNorm)"
                  class="obj-poly"
                />
                <circle v-else :cx="o.nx * 100" :cy="o.nz * 100" r="2.2" class="obj-poly" />
              </g>
            </svg>
            <!-- 点位名与编号锚点使用 HTML 绝对定位保持清晰无拉伸 -->
            <button
              v-for="o in brief.objectives"
              :key="`lbl-${o.uid}`"
              type="button"
              class="obj-tag"
              :class="{ selected: selectedObjectiveUid === o.uid }"
              :style="{ left: `${o.nx * 100}%`, top: `${o.nz * 100}%` }"
              :title="`点击仅看 ${o.name} 周边 3 类战术点位`"
              @click="selectObjective(o.uid)"
            >{{ o.name }}</button>
            <span v-for="h in showDynamic ? dynamicHotspots : []" :key="h.id" class="anchor-pin hotspot"
              :class="h.kind" :style="hotspotStyle(h.x, h.z)" :title="hotspotTitle(h)">
              {{ dynamicBadges[h.kind] }}
            </span>
            <button
              v-for="a in showDynamic ? [] : displayedAnchors"
              :key="a.id"
              type="button"
              class="anchor-pin"
              :class="[a.kind, { active: activeAnchor?.id === a.id, prior: a.priorScore != null, enemy: a.priorScore != null && perspective.isEnemy }]"
              :style="{ left: `${a.nx * 100}%`, top: `${a.nz * 100}%` }"
              :title="pinTitle(a)" :aria-label="pinTitle(a)"
              @click.stop="selectAnchor(a)"
            >{{ a.badge }}</button>
          </div>

          <div class="obj-filter-row">
            <button type="button" class="f-pill" :class="{ active: selectedObjectiveUid === null }" @click="selectedObjectiveUid = null">全图点位</button>
            <button
              v-for="o in brief.objectives"
              :key="`f-${o.uid}`"
              type="button"
              class="f-pill"
              :class="{ active: selectedObjectiveUid === o.uid }"
              @click="selectObjective(o.uid)"
            >{{ o.name }}</button>
          </div>
        </div>

        <div v-if="showDynamic" class="anchor-inspector">
          <ul v-if="dynamicHotspots.length" class="anchor-list hotspot-list">
            <li v-for="h in dynamicHotspots" :key="h.id">
              {{ hotspotTitle(h) }}
            </li>
          </ul>
          <p v-else class="hint">当前条件下无可显示的阶段建议</p>
        </div>
        <div v-else class="anchor-inspector">
          <div v-if="activeAnchor" class="anchor-detail" :class="activeAnchor.kind">
            <div class="ad-head">
              <span class="ad-badge" :class="activeAnchor.kind">{{ activeAnchor.badge }} {{ activeAnchor.label }}</span>
              <span v-if="activeAnchor.priorScore != null" class="prior-label" :class="{ enemy: perspective.isEnemy }">{{ priorBadge }}</span>
              <strong>{{ activeAnchor.objectiveName }}</strong>
              <span class="meta num">距点 {{ activeAnchor.distFromObjWu }} wu</span>
              <span v-if="activeAnchor.elevationM != null" class="meta num">
                高程 {{ activeAnchor.elevationM }}m<template v-if="activeAnchor.deltaElevM != null"> ({{ activeAnchor.deltaElevM >= 0 ? '+' : '' }}{{ activeAnchor.deltaElevM }}m)</template>
              </span>
            </div>
            <div class="ad-reason">{{ activeAnchor.rationale }}</div>
          </div>

          <div class="anchor-list">
            <button
              v-for="a in displayedAnchors"
              :key="`row-${a.id}`"
              type="button"
              class="anchor-row"
              :class="[a.kind, { active: activeAnchor?.id === a.id }]"
              @click="selectAnchor(a)"
            >
              <span class="ar-badge" :class="a.kind">{{ a.badge }}
                <span v-if="a.priorScore != null" class="prior-label" :class="{ enemy: perspective.isEnemy }">{{ priorBadge }}</span>
              </span>
              <strong>{{ a.objectiveName }}</strong>
              <span class="ar-cover">{{ a.coverTag }}</span>
              <span class="ar-dist num">{{ a.distFromObjWu }} wu</span>
            </button>
          </div>
        </div>
      </div>

      <div v-if="brief.elevationSummary" class="elev-strip">
        <span v-if="brief.elevationSummary.highestObjective">制高点：<b>{{ brief.elevationSummary.highestObjective }}</b></span>
        <span v-if="brief.elevationSummary.lowestObjective">低点：<b>{{ brief.elevationSummary.lowestObjective }}</b></span>
        <span class="meta">{{ brief.hasCoverData ? '已加载 3m 地物分类（林缘/道路/建筑/水体）' : '仅高程网格（无地物分类图）' }}</span>
      </div>

      <div v-if="compact" class="compact-list">
        <div v-for="o in brief.objectives" :key="o.uid" class="obj-card" :class="{ selected: selectedObjectiveUid === o.uid }" @click="selectObjective(o.uid)">
          <div class="obj-card-top">
            <strong>{{ o.name }}</strong>
            <span class="num">
              <template v-if="o.elevationM != null">{{ o.elevationM }}m</template>
              <span class="tag" :class="{ high: o.terrainTag === '高地制高点' || o.terrainTag === '高坡', low: o.terrainTag === '低洼谷地' }">
                {{ o.terrainTag }}
              </span>
            </span>
          </div>
          <div class="obj-card-sub num">
            <span>轮/履 {{ formatEta(o.edgeLowerBound.wheeledSec) }}/{{ formatEta(o.edgeLowerBound.trackedSec) }}</span>
            <span>直/机 {{ formatEta(o.edgeLowerBound.heliSec) }}/{{ formatEta(o.edgeLowerBound.jetSec) }}</span>
            <span v-if="o.nearestNeighbor">邻 {{ o.nearestNeighbor.name }} {{ (o.nearestNeighbor.distM / 1000).toFixed(1) }}km</span>
          </div>
        </div>
      </div>

      <div v-else class="table-wrap">
        <table class="obj-table">
          <thead>
            <tr>
              <th class="left">点位</th>
              <th>高程 / 地形</th>
              <th title="按最近地图边界直线距离与 90 / 65 km/h 估算下界">边缘下界 轮/履</th>
              <th title="按最近地图边界直线距离与 250 / 950 km/h 估算下界">边缘下界 直/机</th>
              <th>最近邻点</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="o in brief.objectives" :key="o.uid" :class="{ selected: selectedObjectiveUid === o.uid }" @click="selectObjective(o.uid)">
              <td class="left"><strong>{{ o.name }}</strong></td>
              <td class="num">
                <template v-if="o.elevationM != null">{{ o.elevationM }}m</template>
                <span class="tag" :class="{ high: o.terrainTag === '高地制高点' || o.terrainTag === '高坡', low: o.terrainTag === '低洼谷地' }">
                  {{ o.terrainTag }}
                </span>
              </td>
              <td class="num">{{ formatEta(o.edgeLowerBound.wheeledSec) }} / {{ formatEta(o.edgeLowerBound.trackedSec) }}</td>
              <td class="num">{{ formatEta(o.edgeLowerBound.heliSec) }} / {{ formatEta(o.edgeLowerBound.jetSec) }}</td>
              <td class="num">
                <template v-if="o.nearestNeighbor">
                  {{ o.nearestNeighbor.name }} {{ (o.nearestNeighbor.distM / 1000).toFixed(1) }}km ({{ formatEta(o.nearestNeighbor.wheeledSec) }})
                </template>
                <template v-else>—</template>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-if="brief.shortestLinks.length && !compact" class="links-box">
        <span class="links-title">近邻转点走廊（直线距离 / 轮式-履带）</span>
        <div class="link-chips">
          <span v-for="l in brief.shortestLinks" :key="`${l.from}-${l.to}`" class="link-chip num">
            {{ l.from }} ↔ {{ l.to }} · {{ (l.distM / 1000).toFixed(2) }}km · {{ formatEta(l.wheeledSec) }}/{{ formatEta(l.trackedSec) }}
          </span>
        </div>
      </div>
    </template>
  </section>
</template>

<style scoped>
.map-brief { display: grid; gap: 7px; font-size: 12px; color: var(--bax-fg); }
.map-brief.compact { gap: 5px; font-size: 11px; }
.head-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; }
.perspective-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; }
.map-select {
  padding: 4px 8px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-fg);
  font-size: inherit;
}
.meta { color: var(--bax-soft); font-size: 11px; }
.mode-pill {
  padding: 1px 5px;
  border-radius: 3px;
  font-size: 10px;
  font-weight: 600;
}
.mode-pill.live { background: color-mix(in srgb, var(--bax-good) 20%, transparent); color: var(--bax-good); }
.mode-pill.browse { background: var(--bax-surface-2); color: var(--bax-muted); }
.snap-btn {
  padding: 1px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-fg);
  font-size: 10px;
  cursor: pointer;
}
.deploy-layout {
  display: grid;
  grid-template-columns: minmax(220px, 320px) minmax(0, 1fr);
  gap: 8px;
  align-items: start;
}
.map-brief.compact .deploy-layout {
  grid-template-columns: 1fr;
}
.minimap-panel {
  display: grid;
  gap: 4px;
}
.minimap-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
}
.compass {
  font-size: 10px;
  font-weight: 700;
  color: var(--bax-soft);
  letter-spacing: 0.04em;
}
.kind-toggles { display: flex; flex-wrap: wrap; gap: 3px; }
.k-btn {
  padding: 1px 5px;
  border: 1px solid var(--bax-border);
  border-radius: 3px;
  background: var(--bax-surface-2);
  color: var(--bax-fg);
  font-size: 10px;
  cursor: pointer;
}
.k-btn.recon { border-color: color-mix(in srgb, var(--bax-good) 65%, var(--bax-border)); color: var(--bax-good); }
.k-btn.sam { border-color: color-mix(in srgb, var(--bax-accent) 65%, var(--bax-border)); color: var(--bax-accent); }
.k-btn.ambush { border-color: color-mix(in srgb, var(--bax-warn) 65%, var(--bax-border)); color: var(--bax-warn); }
.k-btn.prior-layer { border-style: dashed; color: var(--bax-accent-text); }
.k-btn.prior-layer.enemy, .f-pill.enemy-view.active { color: var(--bax-foe); border-color: var(--bax-foe); }
.k-btn.off { opacity: 0.4; border-color: var(--bax-border); color: var(--bax-muted); }
.minimap-stage {
  position: relative;
  width: 100%;
  max-height: 290px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  overflow: hidden;
  background: var(--bax-surface-2);
}
.map-brief.compact .minimap-stage { max-height: 210px; }
.minimap-canvas {
  display: block;
  width: 100%;
  height: 100%;
  image-rendering: auto;
}
.minimap-svg {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
.obj-poly {
  fill: color-mix(in srgb, var(--bax-accent) 20%, transparent);
  stroke: var(--bax-fg);
  stroke-width: 0.45;
  stroke-opacity: 0.78;
}
.svg-obj.selected .obj-poly {
  fill: color-mix(in srgb, var(--bax-accent) 40%, transparent);
  stroke: var(--bax-accent);
  stroke-width: 0.9;
  stroke-opacity: 1;
}
.obj-tag {
  position: absolute;
  transform: translate(-50%, -50%);
  padding: 0 3px;
  border: 1px solid color-mix(in srgb, var(--bax-border) 80%, transparent);
  border-radius: 2px;
  background: color-mix(in srgb, var(--bax-surface) 84%, transparent);
  color: var(--bax-fg);
  font-size: 9px;
  font-weight: 700;
  line-height: 1.3;
  cursor: pointer;
  z-index: 2;
}
.obj-tag.selected {
  border-color: var(--bax-accent);
  background: var(--bax-accent);
  color: var(--bax-on-accent);
}
.anchor-pin {
  position: absolute;
  transform: translate(-50%, -50%);
  width: 16px;
  height: 16px;
  padding: 0;
  border-radius: 99px;
  border: 1px solid var(--bax-fg);
  font-size: 10px;
  font-weight: 700;
  line-height: 14px;
  text-align: center;
  cursor: pointer;
  z-index: 3;
  box-shadow: 0 1px 4px #0008;
}
.anchor-pin.recon { background: var(--bax-good); color: #0b1116; }
.anchor-pin.sam_supply { background: var(--bax-accent); color: var(--bax-on-accent); }
.anchor-pin.ambush { background: var(--bax-warn); color: #111; }
.anchor-pin.hotspot { width: auto; min-width: 16px; padding: 0 2px; cursor: default; }
.anchor-pin.enemy_recon, .anchor-pin.enemy_aa { background: var(--bax-surface); color: var(--bax-foe); border-color: var(--bax-foe); }
.anchor-pin.own_recon { background: var(--bax-good); color: #0b1116; }
.anchor-pin.own_aa { background: var(--bax-accent); color: var(--bax-on-accent); }
.anchor-pin.capture_priority { background: var(--bax-warn); color: #111; margin-top: -13px; }
.svg-obj.ally .obj-poly { stroke: var(--bax-good); }
.svg-obj.enemy .obj-poly { stroke: var(--bax-foe); }
.hotspot-list { margin: 0; padding: 0; list-style: none; font-size: 11px; }
.anchor-pin.prior { border-radius: 3px; background: var(--bax-surface); color: var(--bax-accent-text); z-index: 4; }
.anchor-pin.prior.enemy { color: var(--bax-foe); border-color: var(--bax-foe); }
.anchor-pin.active {
  transform: translate(-50%, -50%) scale(1.25);
  outline: 2px solid var(--bax-fg);
  z-index: 5;
}
.obj-filter-row {
  display: flex;
  flex-wrap: wrap;
  gap: 3px;
}
.f-pill {
  padding: 1px 5px;
  border: 1px solid var(--bax-border);
  border-radius: 3px;
  background: var(--bax-surface-2);
  color: var(--bax-soft);
  font-size: 10px;
  cursor: pointer;
}
.f-pill.active {
  border-color: var(--bax-accent);
  color: var(--bax-fg);
  font-weight: 600;
}
.anchor-inspector {
  display: grid;
  gap: 5px;
  min-width: 0;
}
.anchor-detail {
  padding: 6px 8px;
  border: 1px solid var(--bax-border);
  border-left: 3px solid var(--bax-accent);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 3px;
}
.anchor-detail.recon { border-left-color: var(--bax-good); }
.anchor-detail.sam_supply { border-left-color: var(--bax-accent); }
.anchor-detail.ambush { border-left-color: var(--bax-warn); }
.ad-head { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; }
.prior-label { padding: 0 3px; border: 1px dashed currentColor; border-radius: 3px; color: var(--bax-accent-text); font-size: 10px; }
.prior-label.enemy { color: var(--bax-foe); }
.ad-badge {
  padding: 0 5px;
  border-radius: 3px;
  font-size: 10px;
  font-weight: 700;
}
.ad-badge.recon { background: color-mix(in srgb, var(--bax-good) 22%, transparent); color: var(--bax-good); }
.ad-badge.sam_supply { background: color-mix(in srgb, var(--bax-accent) 22%, transparent); color: var(--bax-accent); }
.ad-badge.ambush { background: color-mix(in srgb, var(--bax-warn) 22%, transparent); color: var(--bax-warn); }
.ad-reason { font-size: 11px; color: var(--bax-fg); line-height: 1.4; }
.anchor-list {
  display: grid;
  gap: 3px;
  max-height: 205px;
  overflow-y: auto;
}
.map-brief.compact .anchor-list { max-height: 120px; }
.anchor-row {
  display: grid;
  grid-template-columns: auto auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 5px;
  padding: 3px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-fg);
  font-size: 11px;
  text-align: left;
  cursor: pointer;
}
.anchor-row.active {
  border-color: var(--bax-accent);
  background: color-mix(in srgb, var(--bax-accent) 12%, var(--bax-surface-2));
}
.ar-badge { font-weight: 700; font-size: 11px; }
.ar-badge.recon { color: var(--bax-good); }
.ar-badge.sam_supply { color: var(--bax-accent); }
.ar-badge.ambush { color: var(--bax-warn); }
.ar-cover { color: var(--bax-soft); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ar-dist { color: var(--bax-muted); font-size: 10px; }

.compact-list { display: grid; gap: 4px; max-height: 145px; overflow-y: auto; }
.obj-card {
  padding: 4px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 2px;
  cursor: pointer;
}
.obj-card.selected { border-color: var(--bax-accent); }
.obj-card-top { display: flex; justify-content: space-between; align-items: baseline; gap: 6px; }
.obj-card-sub { display: flex; flex-wrap: wrap; gap: 4px 10px; font-size: 10px; color: var(--bax-soft); }
.disclaimer {
  padding: 4px 7px;
  border-radius: var(--bax-radius-xs);
  border-left: 2px solid var(--bax-warn);
  background: color-mix(in srgb, var(--bax-warn) 12%, transparent);
  color: var(--bax-soft);
  font-size: 11px;
}
.elev-strip { display: flex; flex-wrap: wrap; gap: 6px 14px; font-size: 11px; color: var(--bax-soft); }
.elev-strip b { color: var(--bax-fg); }
.table-wrap { overflow-x: auto; max-height: 200px; overflow-y: auto; }
.obj-table { width: 100%; border-collapse: collapse; }
.obj-table tbody tr { cursor: pointer; }
.obj-table tbody tr.selected { background: color-mix(in srgb, var(--bax-accent) 12%, transparent); }
.obj-table th, .obj-table td {
  padding: 4px 6px;
  border-bottom: 1px solid var(--bax-border);
  text-align: right;
  white-space: nowrap;
}
.obj-table th.left, .obj-table td.left { text-align: left; }
.obj-table th { color: var(--bax-muted); font-weight: 500; font-size: 11px; }
.tag {
  margin-left: 4px;
  padding: 0 4px;
  border-radius: 3px;
  font-size: 10px;
  background: var(--bax-surface-2);
  color: var(--bax-soft);
}
.tag.high { background: color-mix(in srgb, var(--bax-good) 20%, transparent); color: var(--bax-good); }
.tag.low { background: color-mix(in srgb, var(--bax-warn) 20%, transparent); color: var(--bax-warn); }
.links-box { display: grid; gap: 4px; }
.links-title { font-size: 11px; color: var(--bax-muted); }
.link-chips { display: flex; flex-wrap: wrap; gap: 4px 6px; }
.link-chip {
  padding: 2px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-soft);
  font-size: 11px;
}
.hint { margin: 0; color: var(--bax-muted); }
.error { margin: 0; color: var(--bax-bad); }
</style>
