<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { mmss } from "../shared/format";

const props = defineProps<{ start: number; end: number; at?: number }>();
const ticks = computed(() => props.start === props.end ? [0] : [0, .25, .5, .75, 1]);
const fraction = computed(() => props.at == null ? null : (props.at - props.start) / Math.max(1, props.end - props.start));
const ruler = ref<HTMLElement | null>(null);
const width = ref(0);
const labelWidth = ref(0);
let observer: ResizeObserver;
onMounted(() => {
  observer = new ResizeObserver(([entry]) => {
    width.value = entry.contentRect.width;
    labelWidth.value = ruler.value?.querySelector(".tick:last-of-type")?.getBoundingClientRect().width ?? 0;
  });
  observer.observe(ruler.value!);
});
onBeforeUnmount(() => observer.disconnect());

function overlapsCursor(tick: number) {
  if (fraction.value == null) return false;
  const halfLabel = labelWidth.value / 2;
  const center = (position: number) => Math.max(halfLabel, Math.min(width.value - halfLabel, position * width.value));
  return Math.abs(center(tick) - center(fraction.value)) < labelWidth.value + 5;
}
const time = (seconds: number) => mmss(seconds * 1000);
</script>

<template>
  <div ref="ruler" class="time-ruler">
    <span v-for="tick in ticks" :key="tick"
      class="tick" :class="{ first:tick === 0, last:tick === 1, covered:overlapsCursor(tick) }" :style="{ left:tick * 100 + '%' }">
      {{ time(start + (end - start) * tick) }}
    </span>
    <output v-if="at != null && fraction != null" class="timecode" aria-label="当前切片时间"
      :style="{ left:'clamp(3ch, ' + fraction * 100 + '%, calc(100% - 3ch))' }">{{ time(at) }}</output>
  </div>
</template>

<style scoped>
.time-ruler { position:relative; height:2.2em; color:var(--bax-soft); font-size:calc(11px * var(--bax-font-scale)); font-variant-numeric:tabular-nums; }
.tick, .timecode { position:absolute; top:.35em; transform:translateX(-50%); line-height:1.4; white-space:nowrap; }
.tick.first { transform:none; }
.tick.covered { visibility:hidden; }
.tick.last { transform:translateX(-100%); }
.timecode { color:var(--bax-accent); font-weight:600; background:var(--bax-surface-solid); padding-inline:.2em; }
</style>
