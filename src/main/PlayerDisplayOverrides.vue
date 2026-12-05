<script setup lang="ts">
import { computed } from "vue";
import { features, featureName, ratingModes, type DisplayPage, type DisplaySettings, type PageOverride, type Placement, type RatingMode } from "../shared/player-display";

const props = defineProps<{ page: DisplayPage; settings: DisplaySettings }>();
const emit = defineEmits<{ change: [options: PageOverride] }>();
const options = computed(() => props.settings.pages[props.page] ?? {});
const available = computed(() => props.page === "history" ? ["unitPreference"] : features);

function setRating(event: Event) {
  const value = (event.target as HTMLSelectElement).value;
  const next = { ...options.value };
  if (value === "inherit") delete next.rating;
  else next.rating = value as RatingMode;
  emit("change", next);
}
function setPlacement(key: string, event: Event) {
  const value = (event.target as HTMLSelectElement).value;
  const next = { ...options.value };
  const places = { ...next.placements };
  if (value === "inherit") delete places[key];
  else places[key] = value as Placement;
  if (Object.keys(places).length) next.placements = places;
  else delete next.placements;
  emit("change", next);
}
</script>
<template>
  <div class="overrides">
    <label class="rating-option">玩家评级
      <select :value="options.rating ?? 'inherit'" @change="setRating">
        <option value="inherit">跟随全局 · {{ ratingModes[settings.rating] }}</option>
        <option v-for="(name, mode) in ratingModes" :key="mode" :value="mode">{{ name }}</option>
      </select>
    </label>
    <div class="feature-options">
      <label v-for="key in available" :key="key">{{ featureName(key) }}
        <select :value="options.placements?.[key] ?? 'inherit'" @change="setPlacement(key, $event)">
          <option value="inherit">跟随全局 · {{ settings.hidden.includes(key) ? "隐藏" : "显示" }}</option>
          <option value="row">{{ page === "overlay" ? "昵称旁" : "显示" }}</option>
          <option v-if="page === 'overlay'" value="hover">昵称卡</option>
          <option value="hidden">隐藏</option>
        </select>
      </label>
    </div>
    <button v-if="Object.keys(options).length" type="button" @click="emit('change', {})">清除本页例外</button>
  </div>
</template>
<style scoped>
.overrides { padding-block:10px; }
.overrides label { display:flex; gap:8px; align-items:center; justify-content:space-between; }
.rating-option { max-width:25em; font-weight:600; }
.feature-options { margin:8px 0; display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,225px),1fr)); gap:4px 20px; }
select { max-width:100%; min-width:0; color:var(--bax-fg); background:var(--bax-surface); border:1px solid var(--bax-border); border-radius:var(--bax-radius-xs); font:inherit; padding:4px; }
</style>
