<script setup lang="ts">
import { computed, ref } from "vue";
import type { AxisDistribution } from "../shared/engine";
import type { RadarAxis, RadarField } from "../shared/player-analysis";

const props = defineProps<{ axis: RadarAxis; draft: RadarAxis; sample: AxisDistribution; disabled: boolean }>();
const emit = defineEmits<{ adjust: [field: RadarField, value: number] }>();
const svg = ref<SVGSVGElement>();
const drag = ref<{ field: RadarField; max: number; pointer: number } | null>(null);
const left = 48, right = 610, top = 21, bottom = 160;
const format = (n: number) => n.toLocaleString("zh-CN", {maximumFractionDigits: 2});
const sorted = computed(() => props.sample.values);
function quantile(fraction: number) {
  const values = sorted.value;
  const index = (values.length - 1) * fraction;
  const lo = Math.floor(index);
  return values[lo] + (index-lo) * (values[Math.ceil(index)] - values[lo]);
}
function countThrough(value: number) {
  const values = sorted.value;
  let lo = 0, hi = values.length;
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2);
    if (values[mid] <= value) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}
const max = computed(() => {
  if (drag.value) return drag.value.max;
  const values = [1, quantile(.99), props.axis.base, props.draft.median, props.draft.base];
  const extent = Math.max(...values.filter(n => Number.isFinite(n) && n >= 0));
  const unit = 10 ** Math.floor(Math.log10(extent));
  const limit = Math.ceil(extent / (unit / 2)) * (unit / 2);
  if (props.axis.unit === "%") return Math.min(100, limit);
  return Number.isFinite(limit) ? limit : extent;
});
const x = (value: number) => left + (value / max.value) * (right-left);
const y = (fraction: number) => bottom - fraction * (bottom-top);
const curve = computed(() => {
  const values = sorted.value;
  let path = "M " + left + " " + bottom;
  // Draw at most one step per plot pixel. Cutoff counts below always use every player.
  let lastCount = 0;
  for (let pixel = 0; pixel <= right-left; pixel++) {
    const count = countThrough((pixel / (right-left)) * max.value);
    if (count !== lastCount) {
      path += " H " + (left+pixel) + " V " + y(count/values.length).toFixed(2);
      lastCount = count;
    }
  }
  return path + " H " + right;
});
// Separate grab areas vertically so coincident thresholds can still be dragged independently.
const markerPositions = {
  low: { handle: bottom, from: y(.25), to: bottom + 6 },
  median: { handle: y(.5), from: y(.75), to: y(.25) },
  base: { handle: top, from: top - 6, to: y(.75) },
};
const markers = computed(() => (["low","median","base"] as const)
  .map(field => ({field, value:props.draft[field], ...markerPositions[field]}))
  .filter(m => Number.isFinite(m.value) && m.value >= 0 && m.value <= max.value));
const above = computed(() => Number.isFinite(props.draft.base) && props.draft.base >= 0
  ? sorted.value.length - countThrough(props.draft.base) : null);
const below = computed(() => Number.isFinite(props.draft.low) && props.draft.low >= 0
  ? countThrough(props.draft.low) : null);
function start(event: PointerEvent, field: RadarField) {
  if (props.disabled || !event.isPrimary || event.button !== 0) return;
  svg.value?.setPointerCapture(event.pointerId);
  drag.value = { field, max: max.value, pointer: event.pointerId };
}
function move(event: PointerEvent) {
  const active = drag.value, matrix = svg.value?.getScreenCTM();
  if (!active || !matrix || event.pointerId !== active.pointer) return;
  const p = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
  const value = Math.round(100 * Math.max(0,Math.min(1,(p.x-left)/(right-left))) * active.max) / 100;
  emit("adjust", active.field, value);
}
function end(event: PointerEvent) {
  if (drag.value?.pointer === event.pointerId) drag.value = null;
}
</script>

<template>
  <div class="distribution">
    <div class="curve-head"><strong>{{ axis.label }} · 本机累计分布</strong>
      <span>{{ sample.values.length.toLocaleString() }} 名玩家 · {{ sample.matches.toLocaleString() }} 场比赛</span>
    </div>
    <svg ref="svg" viewBox="0 0 620 193" role="img" :aria-label="axis.label+'玩家累计分布，横轴单位为'+axis.unit"
      @pointermove="move" @pointerup="end" @pointercancel="end" @lostpointercapture="end">
      <g v-for="fraction in [0,.5,1]" :key="fraction">
        <line class="grid" :x1="left" :x2="right" :y1="y(fraction)" :y2="y(fraction)" />
        <text :x="left-8" :y="y(fraction)+4" text-anchor="end">{{ fraction*100 }}%</text>
      </g>
      <path class="area" :d="curve + ' V ' + bottom + ' H ' + left + ' Z'" />
      <path class="curve" :d="curve" />
      <g v-for="m in markers" :key="m.field" :class="m.field">
        <line class="marker" :x1="x(m.value)" :x2="x(m.value)" :y1="top-2" :y2="bottom" />
        <circle :cx="x(m.value)" :cy="m.handle" r="4" />
        <line class="hit" :x1="x(m.value)" :x2="x(m.value)" :y1="m.from" :y2="m.to"
          @pointerdown.prevent="start($event,m.field)" />
      </g>
      <text v-for="i in [0,1,2,3,4]" :key="i" :x="x(max*(i/4))" :y="bottom+21"
        :text-anchor="i===4 ? 'end' : 'middle'">{{ format(max*(i/4)) }}</text>
    </svg>
    <div class="curve-legend"><span class="low">低值</span><span class="median">参考线</span><span class="base">高值门槛</span><small>横轴 · {{ axis.unit }}</small></div>
    <div class="summary">
      <div v-for="stat in [{ label: '低值及以下', count: below }, { label: '超过高值门槛', count: above }]" :key="stat.label">
        <span>{{ stat.label }}</span>
        <strong>{{ stat.count == null ? '—' : (stat.count*100/sorted.length).toFixed(1)+'%' }}</strong>
        <span v-if="stat.count != null">{{ stat.count.toLocaleString() }} 人</span>
      </div>
    </div>
    <div class="quantiles">本机分位数　P10 {{ format(quantile(.1)) }}　·　P50 {{ format(quantile(.5)) }}　·　P90 {{ format(quantile(.9)) }}</div>
  </div>
</template>

<style scoped>
.distribution { min-width:0; font-variant-numeric:tabular-nums; }
.curve-head,.curve-legend,.summary { display:flex; gap:8px 14px; align-items:baseline; flex-wrap:wrap; }
.curve-head { justify-content:space-between; }
.curve-head span, .curve-legend, .quantiles, .summary span { color:var(--bax-muted); font-size:calc(12px * var(--bax-font-scale)); }
svg { display:block; width:100%; overflow:visible; margin:8px 0 0; }
text { fill:var(--bax-muted); font:14px var(--bax-font); }
.grid { stroke:var(--bax-border); }
.curve { fill:none; stroke:var(--bax-unit-preference); stroke-width:2.6; }
.area { fill:color-mix(in srgb,var(--bax-unit-preference) 13%,transparent); }
.low { color:var(--bax-muted); } .median { color:var(--bax-friend); } .base { color:var(--bax-accent-text); }
.marker { stroke:currentColor; stroke-width:1.8; }
.low .marker { stroke-dasharray:2 4; } .median .marker { stroke-dasharray:6 4; }
circle { fill:currentColor; pointer-events:none; }
.hit { stroke:transparent; stroke-width:22px; cursor:ew-resize; touch-action:none; }
.curve-legend { align-items:center; }
.curve-legend span::before { content:""; display:inline-block; vertical-align:middle; width:16px; margin-right:5px; border-top:2px solid; }
.curve-legend .low::before { border-top-style:dotted; } .curve-legend .median::before { border-top-style:dashed; }
.curve-legend small { margin-left:auto; font-size:inherit; }
.summary { margin-top:12px; gap:8px 24px; }
.summary > div { display:flex; gap:8px; align-items:baseline; }
.summary strong { font-size:calc(21px * var(--bax-font-scale)); line-height:1; }
.quantiles { margin-top:6px; }
</style>
