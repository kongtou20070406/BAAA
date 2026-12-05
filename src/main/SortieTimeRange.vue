<script setup lang="ts">
import { computed } from "vue";
import SortieTimeRuler from "./SortieTimeRuler.vue";
import { mmss } from "../shared/format";
import { fieldValues, timeBins, type Entry } from "./sortie-layout";

const props = defineProps<{ entries: Entry[]; duration: number; start: number; end: number; sliceAt?: number; selected: Set<number> }>();
const emit = defineEmits<{ slice: [at: number]; range: [start: number, end: number]; select: [entries: Entry[], event: MouseEvent] }>();
const samples = 80;
const sliceMode = computed(() => props.sliceAt != null);
const bins = computed(() => timeBins(props.entries, 0, props.duration, props.duration / samples));
const counts = computed(() => sliceMode.value
  ? fieldValues(props.entries, props.duration, samples)
  : bins.value.map(bin => bin.entries.length));
const peak = computed(() => Math.max(1, ...counts.value));
const time = (seconds: number) => mmss(seconds * 1000);
type Edge = "start" | "end";
let drag: { id: number; edge?: Edge; x: number; start: number; end: number; width: number; moved: boolean } | null = null;
let suppressClick = false;

function begin(event: PointerEvent) {
  if (props.sliceAt != null || event.button !== 0 || drag) return;
  const track = event.currentTarget as HTMLElement;
  const target = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
  const edge = target?.dataset.edge as Edge | undefined;
  drag = { id: event.pointerId, edge, x: event.clientX, start: props.start, end: props.end,
    width: Math.max(1, track.getBoundingClientRect().width), moved: false };
  suppressClick = false;
  (target ?? track).setPointerCapture(event.pointerId);
}

function move(event: PointerEvent) {
  if (!drag || drag.id !== event.pointerId) return;
  const dx = event.clientX - drag.x;
  if (!drag.moved && Math.abs(dx) < 4) return;
  drag.moved = true;
  const delta = Math.round(dx / drag.width * props.duration);
  if (drag.edge === "start") emit("range", Math.max(0, Math.min(drag.end, drag.start + delta)), drag.end);
  else if (drag.edge === "end") emit("range", drag.start, Math.max(drag.start, Math.min(props.duration, drag.end + delta)));
  else {
    const shift = Math.max(-drag.start, Math.min(props.duration - drag.end, delta));
    emit("range", drag.start + shift, drag.end + shift);
  }
}

function finish(event: PointerEvent) {
  if (!drag || drag.id !== event.pointerId) return;
  if (event.type === "pointerup") move(event);
  suppressClick = drag.moved || event.type !== "pointerup";
  drag = null;
}

function choose(units: Entry[], event: MouseEvent) {
  if (!suppressClick || event.detail === 0) emit("select", units, event);
}

function recenter(event: MouseEvent) {
  if (props.sliceAt != null || suppressClick || (event.target as HTMLElement).closest("button")) return;
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  const at = (event.clientX - rect.left) / rect.width * props.duration;
  if (at >= props.start && at <= props.end) return;
  const span = props.end - props.start;
  const start = Math.max(0, Math.min(props.duration - span, Math.round(at - span / 2)));
  emit("range", start, start + span);
}

function edgeKey(event: KeyboardEvent, edge: Edge) {
  const min = edge === "start" ? 0 : props.start;
  const max = edge === "start" ? props.end : props.duration;
  const step = event.shiftKey ? 10 : 1;
  let value = props[edge];
  switch (event.key) {
    case "ArrowLeft": case "ArrowDown": value -= step; break;
    case "ArrowRight": case "ArrowUp": value += step; break;
    case "Home": value = min; break;
    case "End": value = max; break;
    default: return;
  }
  event.preventDefault();
  value = Math.max(min, Math.min(max, value));
  emit("range", edge === "start" ? value : props.start, edge === "end" ? value : props.end);
}
</script>

<template>
  <div class="navigator">
    <div class="overview" role="group" :aria-label="sliceMode ? '全场在场单位分数' : '全场出兵时间条'" :title="sliceAt == null ? '单击统计条选择单位，拖动时间条平移，拖动两端调整范围' : '柱高表示当前筛选下的在场单位总分，拖动以选择统计时刻'" @pointerdown="begin" @pointermove="move"
      @pointerup="finish" @pointercancel="finish" @lostpointercapture="finish" @click="recenter">
      <svg :viewBox="`0 0 ${counts.length * 10} 40`" preserveAspectRatio="none" aria-hidden="true">
        <rect v-for="(count, i) in counts" :key="i" :x="i * 10" :y="38 - count / peak * 32"
          width="8" :height="Math.max(1, count / peak * 32)"
          :fill="!sliceMode && count && bins[i].entries.every(s => selected.has(s.key)) ? 'var(--bax-accent)' : 'var(--bax-muted)'" />
      </svg>
      <input v-if="sliceAt != null" class="slice" type="range" aria-label="在场单位统计时刻" :aria-valuetext="time(sliceAt)"
        min="0" :max="duration" step="1" :value="sliceAt" @input="emit('slice', ($event.target as HTMLInputElement).valueAsNumber)" />
      <template v-else>
      <div class="range-window" :style="{ left: start / duration * 100 + '%', right: (1 - end / duration) * 100 + '%' }"></div>
      <template v-for="(bin, i) in bins" :key="i">
        <button v-if="bin.entries.length" type="button" class="density-bar"
          :style="{ left: i / bins.length * 100 + '%', width: 100 / bins.length + '%', height: bin.entries.length / peak * 80 + '%' }"
          :aria-pressed="bin.entries.every(s => selected.has(s.key))"
          :title="`${time(bin.start)}–${time(bin.end)} · ${bin.entries.length} 次出兵`"
          :aria-label="`${time(bin.start)} 至 ${time(bin.end)}，选择 ${bin.entries.length} 次出兵`"
          @click.stop="choose(bin.entries, $event)"></button>
      </template>
      <button v-for="edge in (['start', 'end'] as const)" :key="edge" type="button" role="slider" class="range-edge" :data-edge="edge"
        :style="{ left: (edge === 'start' ? start : end) / duration * 100 + '%' }"
        :aria-label="edge === 'start' ? '区间开始' : '区间结束'" :aria-valuemin="edge === 'start' ? 0 : start"
        :aria-valuemax="edge === 'start' ? end : duration" :aria-valuenow="edge === 'start' ? start : end"
        :aria-valuetext="time(edge === 'start' ? start : end)" @keydown="edgeKey($event, edge)"></button>
      </template>
    </div>
    <SortieTimeRuler :start="0" :end="duration" :at="sliceAt" />
  </div>
</template>

<style scoped>
.navigator { min-width:0; }
.overview { position: relative; height: 40px; user-select: none; touch-action: none; cursor: grab; }
.slice { appearance:none; position:absolute; inset:0; width:100%; height:100%; margin:0; background:transparent; cursor:ew-resize; }
.slice::-webkit-slider-thumb { appearance:none; height:38px; width:7px; border:1px solid var(--bax-accent); border-radius:2px; background:var(--bax-accent); }
.slice:focus-visible { outline:2px solid var(--bax-accent); outline-offset:-2px; }
.overview svg { display: block; width: 100%; height: 100%; pointer-events: none; }
.overview:active { cursor: grabbing; }
.range-window { position: absolute; inset-block: 0; border-block: 1px solid var(--bax-accent); background: color-mix(in srgb, var(--bax-accent) 15%, transparent); pointer-events: none; }
.density-bar { position: absolute; bottom: 5%; min-width: 0; min-height: 6px; padding: 0; border: 0; border-radius: 0; background: transparent; cursor: pointer; }
.range-edge { position: absolute; inset-block: 0; width: 12px; padding: 0; border: 1px solid var(--bax-accent); border-radius: 3px; background: var(--bax-surface-2); cursor: ew-resize; }
.range-edge[data-edge="start"] { transform: translateX(-100%); }
.range-edge::after { content: ""; position: absolute; inset: 25% 3px; border-inline: 1px solid var(--bax-accent); }
button:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: -2px; z-index: 1; }
</style>
