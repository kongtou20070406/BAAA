<script setup lang="ts">
defineProps<{ rating?: string; numeric?: boolean }>();
</script>

<template>
  <span v-if="rating" class="maggot-rating" :class="{ numeric }" :data-rating="rating" :aria-label="`蛆指数评级 ${rating}`" title="蛆指数评级">{{ numeric ? rating.split(" ")[0] : rating }}</span>
</template>

<style scoped>
.maggot-rating {
  display: inline-block;
  flex: none;
  margin-inline-start: .4em;
  padding: 0 .4em;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  color: var(--bax-accent-text);
  font-size: .85em;
  white-space: nowrap;
}
.maggot-rating.numeric { margin-inline-start: 0; padding-inline: 1px; line-height: 1.25; font-variant-numeric: tabular-nums; }
.maggot-rating[data-rating$=" 神"] { color: var(--bax-tier-1); }
.maggot-rating[data-rating$=" 大腿"] { color: var(--bax-tier-2); }
.maggot-rating[data-rating$=" 平均"] { color: var(--bax-tier-3); }
.maggot-rating[data-rating$=" 小蛆"] { color: var(--bax-tier-4); }
.maggot-rating[data-rating$=" 大蛆"] { color: var(--bax-tier-5); }
</style>
