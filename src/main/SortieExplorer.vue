<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from "vue";
import type { MatchAnalysis } from "../shared/bindings/MatchAnalysis";
import type { PlayerReport } from "../shared/bindings/PlayerReport";
import type { Team } from "../shared/bindings/Team";
import { count, mmss, unitClassNames } from "../shared/format";
import { clusterNearby, unitTiles, lifeMinimum, presenceAt, peakFieldTime, fitMark, inRange, netValue, packLanes } from "./sortie-layout";
import type { Entry } from "./sortie-layout";
import { keysInBox, selectionBox, selectKeys } from "./sortie-selection";
import type { Point, SelectionBox, SelectionMark } from "./sortie-selection";
import SortieTimeRange from "./SortieTimeRange.vue";
import UnitScoreScatter from "./UnitScoreScatter.vue";
import { unitScatter } from "./unit-scatter";
import SortieTimeRuler from "./SortieTimeRuler.vue";
import { scopeDeployments } from "./deployment-models";
import PlayerClassBars, { type ClassBarRow } from "./PlayerClassBars.vue";
import DeploymentTreemap from "./DeploymentTreemap.vue";
import UnitIcon from "./UnitIcon.vue";
import ReturnBadge from "./ReturnBadge.vue";
import CheckFilter from "./CheckFilter.vue";
import { useSnapshot, errorText } from "../shared/engine";
import { useSetting, saveSetting } from "../shared/settings";

const props = defineProps<{ analysis: MatchAnalysis; players: PlayerReport[]; teams: Team[]; teamLabel: (team: Team) => string; teamColor: (team: Team | null) => string; playerColor: (id:number) => string; customColors: boolean; loadingScores: boolean }>();
const emit = defineEmits<{ range: [start: number, end: number] }>();
const mode = ref<"scatter" | "tree" | "players" | "life" | "field">("scatter");
const explorer = ref<HTMLElement | null>(null);
const controls = ref<HTMLElement | null>(null);
const laneId = useId();
const expandedPlayers = ref(new Set<number>());
function togglePlayer(id: number) {
  if (expandedPlayers.value.has(id)) expandedPlayers.value.delete(id);
  else expandedPlayers.value.add(id);
}
const lifeScale = ref(100);
const lifeHeight = computed(() => Math.round(30 * lifeScale.value / 100));
const grouping = ref<"team" | "class">("team");
const team = ref("");
const selectedPlayers = ref<(string | number)[]>([]);
const selectedKinds = ref<(string | number)[]>(Object.keys(unitClassNames));
const playerOptions = computed(() => props.players.filter(p => !team.value || p.team === team.value)
  .map(p => ({ value: p.id, label: playerName(p.id), color:props.playerColor(p.id), group: p.team ? props.teamLabel(p.team) : "队伍未知" })));
const kindOptions = Object.entries(unitClassNames).map(([value, label]) => ({ value, label }));
const query = ref("");
const includeRefunded = ref(true);
const showZero = ref(false);
const batch = ref(0);
const manualSlice = ref<number | null>(null);
const start = ref(0);
const end = ref(1);
const selected = ref<number[]>([]);
const selectedSet = computed(() => new Set(selected.value));
const plot = ref<HTMLElement | null>(null);
const selectionSurface = ref<HTMLElement | null>(null);
const box = ref<SelectionBox | null>(null);
let selectionDrag: { pointerId: number; surface: HTMLElement; anchor: Point; point: Point; client: Point;
  marks: SelectionMark[]; previous: number[]; additive: boolean; moved: boolean } | null = null;
let selectionFrame = 0;
const plotWidth = ref(700);
const preferences = useSetting(useSnapshot(), "ui.sortie");
const heightKey = computed(() => mode.value === "players" ? "playersHeight" : "height");
const plotHeight = ref(400);
const resizeError = ref("");
watch([heightKey, () => preferences.value[heightKey.value]], ([, height]) => { plotHeight.value = Number.isFinite(height) ? Math.max(240, Math.min(2400, height)) : (mode.value === "players" ? 400 : 600); }, { immediate: true });
async function saveHeight() {
  try { await saveSetting(preferences.value, "ui.sortie", { [heightKey.value]: plotHeight.value }); resizeError.value = ""; }
  catch (error) { resizeError.value = errorText(error); }
}
let resizeStart: { y: number; height: number } | null = null;
function resizeBegin(event: PointerEvent) {
  if (event.button !== 0) return;
  resizeStart = { y: event.clientY, height: plotHeight.value };
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}
function resizeMove(event: PointerEvent) {
  if (resizeStart) plotHeight.value = Math.max(240, Math.min(2400, resizeStart.height + event.clientY - resizeStart.y));
}
function resizeEnd() { if (resizeStart) { resizeStart = null; void saveHeight(); } }
function resizeKey(event: KeyboardEvent) {
  if (!["ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
  event.preventDefault();
  plotHeight.value = event.key === "Home" ? 240 : event.key === "End" ? 2400 : Math.max(240, Math.min(2400, plotHeight.value + (event.key === "ArrowDown" ? 60 : -60)));
  void saveHeight();
}
const fullEnd = computed(() => Math.max(1, props.analysis.minutes * 60, props.analysis.durationSecs ?? 0, ...props.analysis.sorties.map((s) => s.spawnSecs)));
const recordEnd = computed(() => Math.max(1, props.analysis.durationSecs ?? 0, ...props.analysis.sorties.flatMap((s) => [s.spawnSecs, s.deathSecs ?? 0, s.refundSecs ?? 0])));
function unitEnd(s: Pick<Entry, "refunded" | "refundSecs" | "deathSecs" | "spawnSecs">) {
  if (s.refunded) return s.refundSecs;
  return Math.max(s.spawnSecs, s.deathSecs ?? recordEnd.value);
}
const entries = computed(() => props.analysis.sorties.map((s, key) => ({ ...s, key, endsAt: unitEnd(s) })));
const owners = computed(() => new Map(props.players.map((p) => [p.id, p])));
const playerName = (id: number) => owners.value.get(id)?.name ?? `ID ${id}`;
const time = (seconds: number) => mmss(seconds * 1000);
const scopeStart = start;
const scopeEnd = end;
const span = computed(() => Math.max(1, end.value - start.value));
function matchesUnit(unit: Pick<Entry, "class" | "unitName">) {
  return selectedKinds.value.includes(unit.class) && unit.unitName.toLowerCase().includes(query.value.trim().toLowerCase());
}
const filtered = computed(() => entries.value.filter((s) =>
  (!team.value || owners.value.get(s.player)?.team === team.value) &&
  selectedPlayers.value.includes(s.player) && matchesUnit(s) &&
  (includeRefunded.value || !s.refunded)));
const sliceAt = computed(() => manualSlice.value ?? peakFieldTime(
  filtered.value, Math.min(start.value, recordEnd.value), Math.min(end.value, recordEnd.value),
));
const scoped = computed(() => filtered.value.filter((s) => inRange(s, scopeStart.value, scopeEnd.value)));
const visiblePlayers = computed(() => props.players.filter((p) => (!team.value || p.team === team.value) && selectedPlayers.value.includes(p.id)));
const scatter = computed(() => unitScatter(visiblePlayers.value, matchesUnit, includeRefunded.value, showZero.value));
const fullRange = computed(() => start.value === 0 && end.value === fullEnd.value);
const wholeReport = computed(() => fullRange.value && includeRefunded.value);
const scopedPlayers = computed(() => scopeDeployments(visiblePlayers.value, wholeReport.value ? null : scoped.value, matchesUnit));
const fieldRows = computed<ClassBarRow[]>(() => {
  const byPlayer = new Map<number, ClassBarRow["models"]>();
  for (const unit of filtered.value) {
    if (presenceAt(unit, sliceAt.value) !== "present") continue;
    const models = byPlayer.get(unit.player) ?? [];
    models.push({ id:unit.unitId, name:unit.unitName, kind:unit.class, value:unit.cost, unitPrice:unit.cost });
    byPlayer.set(unit.player, models);
  }
  return visiblePlayers.value.map(p => ({
    id:p.id, name:playerName(p.id), team:p.team, models:byPlayer.get(p.id) ?? [],
  }));
});
const showLifeIcons = computed(() => lifeHeight.value >= 18);
const allExpanded = computed(() => visiblePlayers.value.length > 0 && visiblePlayers.value.every(p => expandedPlayers.value.has(p.id)));
function toggleVisiblePlayers() {
  const expand = !allExpanded.value;
  for (const p of visiblePlayers.value) {
    if (expand) expandedPlayers.value.add(p.id);
    else expandedPlayers.value.delete(p.id);
  }
}
const detail = computed(() => entries.value.filter((s) => selectedSet.value.has(s.key)));
const summaries = computed(() => props.teams.map((t) => {
  const units = scoped.value.filter((s) => owners.value.get(s.player)?.team === t);
  const classes = Object.entries(unitClassNames).map(([cls, label]) => {
    const matching = units.filter((s) => s.class === cls);
    return { label, count: matching.length, value: netValue(matching) };
  }).filter((x) => x.count);
  return { team: t, entries: units, value: netValue(units), classes };
}));
const rows = computed(() => visiblePlayers.value.filter(() => filtered.value.length && mode.value !== "tree").map((p) => {
  const units = filtered.value.filter((s) => s.player === p.id && (mode.value === "life"
    ? s.spawnSecs <= end.value && (unitEnd(s) ?? s.spawnSecs) >= start.value
    : inRange(s, start.value, end.value)));
  const row = { player: p, count: units.length, expanded: expandedPlayers.value.has(p.id) };
  if (!row.expanded) return { ...row, marks: [], height: 0 };
  const clusters = mode.value === "life" ? units.map((s) => ({ entries: [s], start: s.spawnSecs, end: s.spawnSecs }))
    : clusterNearby(units, span.value, plotWidth.value, batch.value);
  const marks = packLanes(clusters.map((c) => {
    const first = c.entries[0];
    const tiles = unitTiles(c.entries);
    const compact = mode.value === "players";
    const iconWidth = compact ? 34 : Math.round(44 * lifeScale.value / 100);
    const tileWidth = Math.max(compact ? 66 : 76, ...tiles.map((tile) => iconWidth + 3 + (tile.count > 1 ? (String(tile.count).length + 1) * 7 : 0) + (tile.unit.refunded ? 12 : 0)));
    const columns = Math.max(1, Math.min(3, tiles.length, Math.floor((plotWidth.value - 10) / tileWidth)));
    const minimum = mode.value === "life" ? (showLifeIcons.value ? lifeMinimum(iconWidth, first.refunded) : 4)
      : tiles.length === 1 ? lifeMinimum(iconWidth, first.refunded) + (tiles[0].count > 1 ? 22 : 0) : columns * tileWidth + 10;
    const x = Math.max(0, (c.start - start.value) / span.value * plotWidth.value);
    const lifeWidth = ((unitEnd(first) ?? first.spawnSecs) - Math.max(start.value, c.start)) / span.value * plotWidth.value;
    const desiredWidth = mode.value === "life" ? lifeWidth : minimum;
    const height = mode.value === "life" ? lifeHeight.value : Math.ceil(tiles.length / columns) * (compact ? 24 : 32) + (compact ? 4 : 6);
    return { ...c, ...fitMark(x, desiredWidth, plotWidth.value, minimum), iconWidth, tiles, columns, height };
  }));
  const laneHeights: number[] = [];
  const gap = mode.value === "life" ? Math.max(1, Math.round(6 * lifeScale.value / 100)) : 6;
  for (const mark of marks) laneHeights[mark.lane] = Math.max(laneHeights[mark.lane] ?? 0, mark.height + gap);
  const positioned = marks.map((mark) => ({ ...mark, top: 6 + laneHeights.slice(0, mark.lane).reduce((sum, height) => sum + height, 0) }));
  return { ...row, marks: positioned, height: Math.max(48, laneHeights.reduce((sum, height) => sum + height, 0) + 12) };
}));
function setRange(a: number, b: number) {
  const lo = Math.max(0, Math.min(fullEnd.value, Math.round(Math.min(a, b))));
  start.value = lo;
  end.value = Math.max(lo, Math.min(fullEnd.value, Math.round(Math.max(a, b))));
}
function resetFilters() {
  showZero.value = false;
  team.value = ""; selectedPlayers.value = props.players.map(p => p.id); selectedKinds.value = Object.keys(unitClassNames); query.value = ""; includeRefunded.value = true;
}
function select(units: Entry[], event: MouseEvent) { selected.value = selectKeys(selected.value, units.map(s => s.key), event.shiftKey, true); }
function selectionPoint(client: Point, surface: HTMLElement): Point {
  const rect = surface.getBoundingClientRect();
  return { x: Math.max(0, Math.min(rect.width, client.x - rect.left)), y: Math.max(0, Math.min(rect.height, client.y - rect.top)) };
}
function beginSelection(event: PointerEvent) {
  const surface = selectionSurface.value;
  if (mode.value !== "life" || event.button !== 0 || event.pointerType === "touch" || !surface ||
    (event.target as Element).closest("button, a, input, select")) return;
  event.preventDefault();
  surface.focus({ preventScroll: true });
  const rect = surface.getBoundingClientRect();
  const client = { x: event.clientX, y: event.clientY };
  const point = selectionPoint(client, surface);
  const marks = [...surface.querySelectorAll<HTMLElement>(".mark")].map(el => {
    const bounds = el.getBoundingClientRect();
    return { key: Number(el.dataset.key), x: bounds.left - rect.left, y: bounds.top - rect.top, width: bounds.width, height: bounds.height };
  });
  selectionDrag = { pointerId: event.pointerId, surface, anchor: point, point, client, marks,
    previous: [...selected.value], additive: event.shiftKey, moved: false };
  surface.setPointerCapture(event.pointerId);
}
function applySelection() {
  const drag = selectionDrag;
  if (!drag) return;
  const next = selectionBox(drag.anchor, drag.point);
  drag.moved ||= Math.max(next.width, next.height) >= 4;
  if (!drag.moved) return;
  box.value = next;
  selected.value = selectKeys(drag.previous, keysInBox(next, drag.marks), drag.additive);
}
function moveSelection(event?: PointerEvent) {
  const drag = selectionDrag;
  if (!drag || (event && event.pointerId !== drag.pointerId)) return;
  if (event) drag.client = { x: event.clientX, y: event.clientY };
  drag.point = selectionPoint(drag.client, drag.surface);
  cancelAnimationFrame(selectionFrame);
  selectionFrame = requestAnimationFrame(applySelection);
}
function closeSelection(cancelled = false) {
  const drag = selectionDrag;
  if (!drag) return;
  cancelAnimationFrame(selectionFrame);
  if (cancelled) selected.value = drag.previous;
  selectionDrag = null;
  box.value = null;
  if (drag.surface.hasPointerCapture(drag.pointerId)) drag.surface.releasePointerCapture(drag.pointerId);
}
function finishSelection(event: PointerEvent) {
  const drag = selectionDrag;
  if (!drag || event.pointerId !== drag.pointerId) return;
  drag.point = selectionPoint({ x: event.clientX, y: event.clientY }, drag.surface);
  applySelection();
  if (!drag.moved && !drag.additive) selected.value = [];
  closeSelection();
}
function escapeSelection(event: KeyboardEvent) {
  if (event.key !== "Escape") return;
  if (selectionDrag) closeSelection(true);
  else selected.value = [];
  event.stopPropagation();
}
function endLabel(s: Entry) {
  if (s.refunded) return "回收";
  if (s.deathSecs != null) return "阵亡";
  return props.analysis.durationSecs != null ? "比赛结束" : "记录结束";
}

function displayName(s: Entry) {
  return s.unitName === `单位 #${s.unitId}` ? "未知单位" : s.unitName;
}

function title(units: Entry[]) {
  return units.map(s => {
    const points = `${s.cost}分`;
    const at = unitEnd(s);
    const range = at == null ? `${time(s.spawnSecs)} 出兵 · 回收时间未知` : `${time(s.spawnSecs)}–${time(at)} ${endLabel(s)}`;
    return `${displayName(s)} · ${range} · ${points}`;
  }).join("\n");
}
function selectFromTimeBar(units: Entry[], event: MouseEvent) {
  if (mode.value === "tree") mode.value = "life";
  select(units, event);
  for (const unit of units) {
    if (selectedSet.value.has(unit.key)) expandedPlayers.value.add(unit.player);
  }
}
let observer: ResizeObserver | undefined;
let resizeFrame = 0;
onMounted(() => {
  observer = new ResizeObserver(([entry]) => {
    cancelAnimationFrame(resizeFrame);
    resizeFrame = requestAnimationFrame(() => { plotWidth.value = Math.max(1, entry.contentRect.width); });
  });
  if (plot.value) observer.observe(plot.value);
});
watch(plot, (current, previous) => {
  if (previous) observer?.unobserve(previous);
  if (current) observer?.observe(current);
});
onBeforeUnmount(() => { observer?.disconnect(); cancelAnimationFrame(resizeFrame); closeSelection(true); });
watch(() => props.analysis.matchId, () => { start.value = 0; end.value = fullEnd.value; manualSlice.value = null; selected.value = []; expandedPlayers.value.clear(); resetFilters(); }, { immediate: true });
watch(fullEnd, (next, previous) => {
  if (end.value === previous || end.value > next) end.value = next;
  if (start.value > end.value) start.value = end.value;
});
watch(recordEnd, limit => {
  if (manualSlice.value != null) manualSlice.value = Math.min(manualSlice.value, limit);
});
watch(() => mode.value === "scatter" ? [0, fullEnd.value] : mode.value === "field" ? [sliceAt.value, sliceAt.value] : [start.value, end.value],
  ([from, to]) => emit("range", from, to), { immediate: true });
watch([filtered, mode, scopeStart, scopeEnd], () => { closeSelection(); selected.value = []; }, { flush: "sync" });
watch(mode, async next => {
  if (next === "field" && manualSlice.value != null) {
    manualSlice.value = Math.min(recordEnd.value, end.value, Math.max(start.value, manualSlice.value));
  }
  // 在切换内容高度之前，判断工具栏是否已经吸顶。
  const pinned = explorer.value && controls.value &&
    controls.value.getBoundingClientRect().top > explorer.value.getBoundingClientRect().top + 1;
  await nextTick();
  if (plot.value) plot.value.scrollTop = 0;
  if (pinned) explorer.value?.scrollIntoView({ block: "start", inline: "nearest", behavior: "instant" });
});
</script>

<template>
  <section ref="explorer" class="explorer" :class="{ compact:mode === 'players' }" aria-label="单位分析">
    <div ref="controls" class="explorer-controls">
    <div class="heading"><h3>单位分析</h3><span v-if="mode === 'scatter'" class="muted">全场 · {{ count(scatter.eligible) }} 次出兵</span><span v-else-if="mode !== 'field'" class="muted">{{ count(scoped.length) }} 次 · {{ time(scopeStart) }}–{{ time(scopeEnd) }}</span></div>
    <div class="modes" role="group" aria-label="分析视图">
      <button v-for="item in ([['scatter', '价值与摧毁'], ['field', '在场单位'], ['life', '存续时间'], ['players', '出兵批次'], ['tree', '出兵分布']] as const)" :key="item[0]" :aria-pressed="mode === item[0]" @click="mode = item[0]">{{ item[1] }}</button>
    </div>
    <div class="filters">
      <label>队伍<select v-model="team" class="dropdown-trigger"><option value="">双方队伍</option><option v-for="t in teams" :key="t" :value="t">{{ teamLabel(t) }}</option></select></label>
      <CheckFilter v-model="selectedPlayers" label="玩家" :options="playerOptions" allow-solo />
      <CheckFilter v-model="selectedKinds" label="兵种" :options="kindOptions" />
      <label class="search">单位<input v-model="query" type="search" placeholder="搜索单位名称" /></label>
      <label class="check"><input v-model="includeRefunded" type="checkbox" />包含回收</label>
      <button @click="resetFilters">重置筛选</button>
    </div>

      <div v-if="mode !== 'scatter'" class="toolbar">
        <span v-if="mode === 'field'" class="muted">统计时刻</span>
        <button v-if="mode === 'life' || mode === 'players'" type="button" :disabled="!rows.length"
          @click="toggleVisiblePlayers">{{ allExpanded ? "收起全部" : "展开全部" }}</button>
        <button v-if="mode !== 'field' && !fullRange" type="button" @click="setRange(0, fullEnd)">全局</button>
        <div v-if="mode === 'tree'" class="grouping" role="group" aria-label="出兵分布归类">
          <span>归类</span>
          <button type="button" :aria-pressed="grouping === 'team'" @click="grouping = 'team'">按队伍</button>
          <button type="button" :aria-pressed="grouping === 'class'" @click="grouping = 'class'">按单位类型</button>
        </div>
        <label v-if="mode === 'players'">批次<select v-model.number="batch"><option :value="0">自动密度</option><option :value="5">5 秒</option><option :value="15">15 秒</option><option :value="30">30 秒</option></select></label>
        <label v-if="mode === 'life'" class="life-scale">纵向缩放 <input v-model.number="lifeScale" type="range" min="10" max="100" step="10" />
          <output>{{ lifeScale }}%</output></label>
      </div>
      <div v-if="mode !== 'scatter'" class="time-strip">
        <SortieTimeRange :entries="filtered" :duration="mode === 'field' ? recordEnd : fullEnd" :start="start" :end="end"
          :slice-at="mode === 'field' ? sliceAt : undefined" :selected="selectedSet"
          @slice="manualSlice = $event" @range="setRange" @select="selectFromTimeBar" />
      </div>
    </div>
    <UnitScoreScatter v-if="mode === 'scatter'" v-model:show-zero="showZero" :data="scatter" :loading="loadingScores" :team-label="teamLabel" :team-color="teamColor"
      :selected-players="customColors && visiblePlayers.length < players.length ? visiblePlayers : null" :player-color="playerColor" />
    <KeepAlive>
      <DeploymentTreemap v-if="mode === 'tree'" :grouping="grouping" :players="scopedPlayers" :teams="teams" :team-label="teamLabel" :team-color="teamColor" :player-color="playerColor" />
    </KeepAlive>
    <template v-if="mode === 'field'">
      <PlayerClassBars :rows="fieldRows" :teams="teams" :team-label="teamLabel" :team-color="teamColor" :player-color="playerColor" metric="在场价值" label="各玩家在场单位" />
      <p class="muted">按原出兵玩家归属，已知阵亡或回收的单位在离场时刻移出。</p>
    </template>
    <template v-if="mode === 'life' || mode === 'players'">
    <div ref="plot" class="plot" :style="{ maxHeight: `${plotHeight}px` }" @scroll="moveSelection()">
      <SortieTimeRuler v-if="!fullRange" class="plot-ruler" :start="start" :end="end" />
        <div :key="mode" ref="selectionSurface" class="plot-content" :class="{ selecting: box }" :tabindex="mode === 'life' ? 0 : undefined" :aria-label="mode === 'life' ? '存续时间单位选择' : undefined" @pointerdown="beginSelection" @pointermove="moveSelection" @pointerup="finishSelection" @pointercancel="closeSelection(true)" @lostpointercapture="closeSelection(true)" @keydown="escapeSelection">
        <div v-for="row in rows" :key="row.player.id" class="timeline-row">
          <div class="player-heading">
            <button type="button" class="player-toggle" :aria-expanded="row.expanded" :aria-controls="`${laneId}-${row.player.id}`" @click="togglePlayer(row.player.id)">
              <span class="chevron" aria-hidden="true"></span>
              <span class="player-name" :style="{ borderInlineStartColor: playerColor(row.player.id) }">{{ playerName(row.player.id) }}</span>
              <small>{{ count(row.count) }} {{ mode === 'life' ? '条记录' : '次出兵' }}</small>
            </button>
            <button v-if="row.expanded" class="only-player text-button" @click="selectedPlayers = [row.player.id]">只看此玩家</button>
          </div>
          <div v-show="row.expanded" :id="`${laneId}-${row.player.id}`" class="lane" :style="{ height: `${row.height}px` }">
            <i v-for="n in 5" :key="n" class="gridline" :style="{ left: `${(n - 1) * 25}%` }" />
            <button v-for="mark in row.marks" :key="mark.entries[0].key" :data-key="mark.entries[0].key" class="mark" :class="{ thin:mode === 'life' && !showLifeIcons, batch: mode !== 'life', life: mode === 'life' && unitEnd(mark.entries[0]) != null, selected: mark.entries.some((s) => selectedSet.has(s.key)) }" :style="{ left: `${mark.x}px`, top: `${mark.top}px`, height: `${mark.height}px`, width: `${mark.width}px`, '--team-color': playerColor(row.player.id) }" :title="title(mark.entries)" :aria-label="title(mark.entries)" :aria-pressed="mark.entries.some((s) => selectedSet.has(s.key))" @click="select(mark.entries, $event)">
              <template v-if="mode === 'life'">
                <span v-if="showLifeIcons" class="mark-visual" :style="{ width: `${mark.iconWidth}px` }">
                  <UnitIcon unit-only :id="mark.entries[0].unitId" :thumbnail="mark.entries[0].thumbnail" :name="mark.entries[0].unitName" :kind="mark.entries[0].class" />
                </span>
                <span v-if="showLifeIcons && mark.width >= 110" class="mark-name">{{ mark.entries[0].unitName }}</span>
                <ReturnBadge v-if="showLifeIcons && mark.entries[0].refunded" class="refund-corner" />
              </template>
              <span v-else class="batch-units" :style="{ gridTemplateColumns: `repeat(${mark.columns}, minmax(0, 1fr))` }">
                <span v-for="tile in mark.tiles" :key="tile.key" class="batch-unit" :class="{ 'has-rtb': tile.unit.refunded }">
                  <UnitIcon :id="tile.unit.unitId" :thumbnail="tile.unit.thumbnail" :name="tile.unit.unitName" :kind="tile.unit.class" unit-only />
                  <b v-if="tile.count > 1">×{{ tile.count }}</b>
                  <ReturnBadge v-if="tile.unit.refunded" class="refund-corner" />
                </span>
              </span>

            </button>
          </div>
        </div>
      <p v-if="!filtered.length" class="empty">没有符合筛选的出兵记录。<button @click="resetFilters">清除筛选</button></p>
      <p v-else-if="!scoped.length && mode !== 'life'" class="empty">所选时间范围内没有出兵。</p>
        <div v-if="box" class="selection-box" :style="{ left: `${box.x}px`, top: `${box.y}px`, width: `${box.width}px`, height: `${box.height}px` }" aria-hidden="true" />
        </div>
    </div>
    <div class="resize-handle" role="separator" tabindex="0" aria-label="调整出兵时间线最大高度" aria-orientation="horizontal" :aria-valuenow="plotHeight" :aria-valuemin="240" :aria-valuemax="2400" @pointerdown="resizeBegin" @pointermove="resizeMove" @pointerup="resizeEnd" @pointercancel="resizeEnd" @lostpointercapture="resizeEnd" @keydown="resizeKey"><span /></div>
    <p v-if="resizeError" class="error">高度保存失败：{{ resizeError }}</p>
    <div class="symbol-legend" aria-label="图标说明">
      <span><ReturnBadge />已回收</span>
    </div>

    <div class="analysis-bottom">
      <section class="interval" aria-label="区间投入统计">
        <h4>区间投入 <span class="muted">{{ time(scopeStart) }}–{{ time(scopeEnd) }}</span></h4>
        <p class="muted">按当前筛选和出兵时间统计，回收计次数、净价值记 0。</p>
        <div class="comparison"><div v-for="s in summaries" :key="s.team"><strong :style="{ color: teamColor(s.team) }">{{ teamLabel(s.team) }}</strong><p><b>{{ count(s.entries.length) }}</b> 次 <span class="muted">/</span> <b>{{ count(s.value) }} 分</b> 净投入价值</p><div v-for="c in s.classes" :key="c.label" class="stat-line"><span>{{ c.label }}</span><span>{{ c.count }} 次 · {{ s.value ? Math.round(c.value / s.value * 100) : 0 }}%</span></div></div></div>
        <details><summary>各玩家投入</summary><div v-for="p in visiblePlayers" :key="p.id" class="stat-line"><button class="text-button" @click="selectedPlayers = [p.id]">{{ playerName(p.id) }}</button><span>{{ scoped.filter((s) => s.player === p.id).length }} 次 · {{ count(netValue(scoped.filter((s) => s.player === p.id))) }} 分</span></div></details>
      </section>
      <section class="detail" aria-label="选中单位详情" aria-live="polite">
        <div class="heading"><h4>单位详情 <span v-if="detail.length" class="muted">{{ detail.length }} 次出兵</span></h4><button v-if="detail.length" @click="selected = []">取消选择</button></div>
        <p v-if="!detail.length" class="muted">点击时间线上的单位，详情固定在这里。</p>
        <div v-else class="detail-list">
          <article v-for="s in detail" :key="s.key">
            <div class="unit-title">
              <UnitIcon unit-only :id="s.unitId" :thumbnail="s.thumbnail" :name="displayName(s)" :kind="s.class" />
              <button class="text-button" @click="query = s.unitName">{{ displayName(s) }}</button>
              <span v-for="(option, index) in s.configuration" :key="index" class="config-option">{{ option }}</span>
              <span class="muted">{{ unitClassNames[s.class] }}</span>
              <ReturnBadge v-if="s.refunded" />
            </div>
            <p><span v-if="owners.get(s.player)?.name">{{ owners.get(s.player)?.name }} · </span>{{ s.cost }}分 · 阵亡 CD {{ s.loadout?.deathCooldownSecs != null ? time(s.loadout.deathCooldownSecs) : '未知' }}</p>
            <p class="sortie-times">出兵 {{ time(s.spawnSecs) }} · <template v-if="s.endsAt != null">{{ endLabel(s) }} {{ time(s.endsAt) }} · 存续 {{ time(s.endsAt - s.spawnSecs) }}</template><template v-else>回收时间未知</template></p>
            <p>击毁 {{ s.kills }}<span v-if="s.airdropped"> · 空投</span><span v-if="s.transferredTo != null"> · 转交给 {{ owners.get(s.transferredTo)?.name ?? '队友' }}</span></p>
          </article>
        </div>
      </section>
    </div>
    </template>
  </section>
</template>

<style scoped>
.explorer { margin: 24px 0; min-width: 0; font-size: calc(13px * var(--bax-font-scale)); font-variant-numeric: tabular-nums; container-type: inline-size; }
.explorer-controls { position: sticky; top: 0; z-index: 5; background: var(--bax-surface-solid); padding: 10px 0 2px; border-bottom: 1px solid var(--bax-border); }
.heading, .toolbar, .filters, .modes { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
.heading { justify-content: space-between; }
h3, h4 { margin: 0; color: var(--bax-fg); font-size: calc(14px * var(--bax-font-scale)); }
h4 { font-size: calc(13px * var(--bax-font-scale)); }
.muted, small { color: var(--bax-soft); font-size: calc(12px * var(--bax-font-scale)); }
.modes { margin: 12px 0 16px; border-bottom: 1px solid var(--bax-border); gap: 16px; }
.modes button { border: 0; border-bottom: 2px solid transparent; border-radius: 0; background: transparent; padding: 8px 0; color: var(--bax-soft); }
.modes button[aria-pressed="true"] { color: var(--bax-fg); border-bottom-color: var(--bax-accent); }
.filters { align-items: end; gap: 12px; }
label { display: flex; flex-direction: column; gap: 5px; color: var(--bax-soft); font-size: calc(12px * var(--bax-font-scale)); }
select, input[type="search"] { min-height: 32px; padding: 4px 8px; border: 1px solid var(--bax-faint); border-radius: var(--bax-radius-xs); background: var(--bax-surface-2); color: var(--bax-fg); max-width: 190px; }
.search { flex: 1; min-width: 140px; }.search input { width: 100%; max-width: none; }
.check { flex-direction: row; align-items: center; min-height: 32px; }
.toolbar { min-height:32px; margin:12px 0 8px; }.toolbar label { flex-direction: row; align-items: center; margin-left: auto; }
.grouping { display:flex; align-items:center; flex-wrap:wrap; gap:8px; }
.grouping span { color:var(--bax-muted); }
.grouping button[aria-pressed=true] { border-color:var(--bax-accent); background:var(--bax-selected-bg); }
.time-strip, .plot { scrollbar-gutter:stable; }
/* Reserve space outside the plot for the range handles, keeping the first and last bins clickable. */
.time-strip { overflow:hidden; margin-inline:-12px; padding-inline:12px; }
.plot-ruler { position:sticky; top:0; z-index:2; background:var(--bax-surface-solid); }
.plot { min-width: 0; overflow: auto; scrollbar-color: var(--bax-faint) var(--bax-surface); }
.plot-content { position: relative; }
@media (prefers-reduced-motion: no-preference) { .plot-content { animation: timeline-in 180ms ease-out; } }
@keyframes timeline-in { from { opacity: 0; } to { opacity: 1; } }
.plot-content:focus-visible { outline: 1px solid var(--bax-accent); outline-offset: -1px; }
.plot-content.selecting { user-select: none; cursor: crosshair; }
.selection-box { position: absolute; z-index: 3; pointer-events: none; border: 1px solid var(--bax-accent); background: color-mix(in srgb, var(--bax-accent) 15%, transparent); }
.life-scale input { width:clamp(64px,8vw,110px); accent-color:var(--bax-accent); }
.life-scale output { min-width:4ch; }
.mark.thin { min-height:0; padding:0; border:0; background:var(--team-color); }
.mark.thin.selected { outline-offset:0; }
.detail { display: flex; flex-direction: column; min-height: 0; }
.detail-list { flex: 1 1 0; contain: size; min-height: 0; overflow: auto; margin-top: 8px; scrollbar-color: var(--bax-faint) var(--bax-surface); }
.player-heading:hover, .stat-line:hover, .detail-list article:hover, .stat-line:focus-within, .detail-list article:focus-within { background: var(--bax-row-hover); }
.resize-handle { height: 18px; display: grid; place-items: center; cursor: ns-resize; touch-action: none; border-top: 1px solid var(--bax-border); }
.resize-handle span { width: 40px; height: 3px; background: var(--bax-faint); border-radius: min(2px, var(--bax-radius-xs)); }
.resize-handle:hover span, .resize-handle:focus-visible span { background: var(--bax-accent); }
.resize-handle:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.timeline-row + .timeline-row { border-top: 1px solid var(--bax-border); }
.player-heading { display: flex; align-items: center; gap: 12px; }
.player-toggle { display: flex; align-items: center; gap: 8px; flex: 1; min-width: 0; min-height: 32px; padding: 4px 8px; border: 0; border-radius: 0; text-align: left; background: transparent; }
.player-toggle:focus-visible { outline-offset: -2px; }
.player-name { overflow-wrap:anywhere; border-inline-start:3px solid; padding-inline-start:5px; }
.player-toggle small { margin-left: auto; white-space: nowrap; }
.chevron { width: 6px; height: 6px; flex: none; border: solid var(--bax-soft); border-width: 1.5px 1.5px 0 0; transform: rotate(45deg); }
.player-toggle[aria-expanded="true"] .chevron { transform: rotate(135deg); }
.only-player { flex: none; margin-right: 8px; font-size: calc(12px * var(--bax-font-scale)); }
.lane { position: relative; }.gridline { position: absolute; top: 0; bottom: 0; width: 1px; background: var(--bax-border); pointer-events: none; }
.gridline:last-of-type { transform: translateX(-1px); }
.mark { position: absolute; display: flex; align-items: center; justify-content: flex-start; gap: 3px; height: 30px; padding: 0 4px; border-radius: var(--bax-radius-xs); border-color: var(--bax-faint); overflow: hidden; font-size: 11px; /* 固定尺寸框，字号不缩放 */ }
.mark > * { pointer-events: none; }
.config-option { padding: 1px 6px; border-radius: var(--bax-radius-xs); background: var(--bax-surface-2); color: var(--bax-soft); font-size: calc(12px * var(--bax-font-scale)); }
.sortie-times { font-variant-numeric: tabular-nums; }
.mark-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }.mark b { margin-left: auto; flex-shrink: 0; }
.mark.batch { color: var(--bax-glyph); }.mark.life { border-bottom: 2px solid var(--team-color); }.mark.selected { outline: 2px solid var(--bax-accent); outline-offset: 1px; }
.mark-visual { display: flex; align-items: center; justify-content: center; flex: 0 0 auto; height: 100%; min-width: 0; }
.mark-visual :deep(.unit-icon) { width: 100%; height: 100%; object-fit: contain; flex-shrink: 0; }
.mark .refund-corner { position: absolute; right: 1px; bottom: 1px; width: 10px; height: 10px; pointer-events: none; }
.symbol-legend { display: flex; flex-wrap: wrap; gap: 8px 16px; margin: 0 0 18px; font-size: calc(12px * var(--bax-font-scale)); color: var(--bax-soft); }
.symbol-legend > span { display: inline-flex; align-items: center; gap: 6px; }
.symbol-legend :deep(.unit-glyph) { flex-shrink: 0; }
.batch-units { display: grid; width: 100%; gap: 0; }
.batch-unit { display: flex; align-items: center; position: relative; height: 32px; min-width: 0; }

.batch-unit :deep(.unit-icon) { width: 44px; height: 24px; flex-shrink: 0; }
.batch-unit b { position: absolute; left: 46px; top: 4px; margin: 0; padding: 0; font-size: 11px; line-height: 12px; white-space: nowrap; /* 固定尺寸框，字号不缩放 */ }
.mark .batch-unit .refund-corner { left: 46px; right: auto; bottom: 4px; }
.compact .batch-unit {height:24px;}
.compact .batch-unit :deep(.unit-icon), .compact .batch-unit :deep(.missing-unit) {width:34px;height:20px;}
.compact .batch-unit b {left:36px;top:1px;}
.compact .mark .batch-unit .refund-corner {left:36px;bottom:1px;}
.legend { margin: 10px 0 18px; line-height: 1.7; }.empty { padding: 24px 0; text-align: center; color: var(--bax-soft); }
.analysis-bottom { display: grid; grid-template-columns: 1fr 1fr; border-top: 1px solid var(--bax-border); gap: 24px; padding-top: 16px; }.analysis-bottom > section { min-width: 0; }.comparison { display: grid; grid-template-columns: 1fr 1fr; gap: 24px; }.comparison p { font-size: calc(12px * var(--bax-font-scale)); }.comparison b { font-size: calc(16px * var(--bax-font-scale)); font-weight: 500; }.stat-line { display: flex; justify-content: space-between; gap: 10px; padding: 3px 0; font-size: calc(12px * var(--bax-font-scale)); }.stat-line > span:last-child { white-space: nowrap; }.detail-list article { padding: 10px 0; border-bottom: 1px solid var(--bax-border); }.detail-list p { margin: 4px 0; font-size: calc(12px * var(--bax-font-scale)); line-height: 1.8; }.unit-title { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }.text-button { border: 0; background: transparent; padding: 0; text-align: left; color: var(--bax-link); }.text-button:hover { text-decoration: underline; }details { margin-top: 12px; }summary { cursor: pointer; color: var(--bax-soft); }
button:focus-visible, input:focus-visible, select:focus-visible, summary:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 3px; }
@media (max-width: 850px) { .filters label:not(.check) { flex: 1 1 140px; }.filters select { max-width: none; width: 100%; }.toolbar label { margin-left: 0; } }
@container (max-width: 680px) {
  .analysis-bottom { grid-template-columns: minmax(0, 1fr); }
  .detail-list { flex: auto; contain: none; max-height: 60vh; }
}
@media (max-width: 500px) { .comparison { gap: 12px; }.modes { gap: 12px; } }
</style>
