<script setup lang="ts">
import { computed } from "vue";
import type { UnitPreference } from "./bindings/UnitPreference";
import { calibratedAxes, leadingPreference, preferenceAxes } from "./player-analysis";
import { useSnapshot } from "./engine";
import { useRadarBaselines } from "./settings";
import HoverTip from "./HoverTip.vue";
import PlayerRadar from "./PlayerRadar.vue";

const props = defineProps<{ preference?: UnitPreference }>();
const baselines = useRadarBaselines(useSnapshot());
const axes = computed(() => calibratedAxes(preferenceAxes, baselines.value));
const values = computed(() => preferenceAxes.map(axis => props.preference?.percents[axis.key] ?? 0));
const badge = computed(() => {
  const stats = props.preference;
  if (!stats) return null;
  const top = leadingPreference(stats, axes.value);
  if (!top) return null;
  return {
    key: "unitPreference", symbol: top.symbol, title: "单位偏好 · " + top.label,
    detail: `${stats.games} 场有效排位中，${top.label}的场均出兵价值占比为 ${top.percent.toFixed(2)}%，超过该兵种的高值门槛（${top.threshold.toFixed(2)}%），为门槛的 ${top.ratio.toFixed(2)} 倍。`,
  };
});
</script>
<template>
  <HoverTip v-if="badge && preference" :items="[badge]">
    <template #default="{ trigger }">
      <span class="unit-preference" :aria-label="badge.title" v-bind="trigger(badge.key)">{{ badge.symbol }}</span>
    </template>
    <template #graphic>
      <PlayerRadar compact title="单位偏好" :axes="preferenceAxes" :games="preference.games" :values="values" />
    </template>
  </HoverTip>
</template>
<style scoped>
.unit-preference { display: inline-grid; place-items: center; flex: none; width: 1.45em; height: 1.45em;
  color: var(--bax-unit-preference); border: 1px solid currentColor; border-radius: 3px; font-size: .86em; line-height: 1;
  background: color-mix(in srgb, var(--bax-unit-preference) 10%, var(--bax-surface)); cursor: help; }
</style>
