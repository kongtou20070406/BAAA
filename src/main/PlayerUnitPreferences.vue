<script setup lang="ts">
import type { unitPreferenceSections } from "../shared/player-analysis";
import UnitIcon from "./UnitIcon.vue";
defineProps<{ sections: ReturnType<typeof unitPreferenceSections>; compact?: boolean }>();
</script>
<template>
  <section v-for="s in sections" :key="s.title" class="preferences" :class="{ compact }">
    <h3>{{ s.title }}</h3><p v-if="!compact" class="hint">{{ s.scope }} · 最近 20 场多人对战中 {{ s.samples }} 场有效记录 · {{ s.opening ? "按出场率排序" : "按累计出兵价值排序" }}</p>
    <ol v-if="s.top.length">
      <li v-for="{unit,games,score} in s.top" :key="unit.id">
        <UnitIcon :id="unit.id" :name="unit.name" :kind="unit.class" />
        <span>{{ unit.name }}</span><b>{{ s.opening ? Math.round(games/s.samples*100)+"%" : score.toLocaleString()+" 分" }}</b>
        <small v-if="!compact">{{ s.opening ? games+"/"+s.samples+" 场" : "占总出兵价值 "+(score/s.totalScore*100).toFixed(1)+"%" }}</small>
      </li>
    </ol><p v-else-if="compact" class="hint">暂无数据</p>
    <p v-else class="hint">{{ s.opening ? "暂无可统计的单位。" : s.samples ? "有效对局的出兵价值为零。" : "暂无可核对的出兵价值明细。" }}</p>
  </section>
</template>
<style scoped>
h3 {margin-bottom:4px;}p {margin:4px 0 10px;}
ol {list-style:none;display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,105px),1fr));gap:12px;padding:0;margin:0;}
li {display:grid;grid-row:span 4;grid-template-rows:subgrid;row-gap:3px;align-items:end;overflow-wrap:anywhere;font-size:calc(13px * var(--bax-font-scale));}
b,small {font-variant-numeric:tabular-nums;}small {color:var(--bax-muted);}
.compact { min-width:0; border-top:1px solid var(--bax-border); padding-top:8px; }
.compact h3 { margin:0 0 4px; font-size:1em; }
.compact ol { grid-template-columns:minmax(0,1fr); gap:2px; }
.compact li { grid-row:auto; grid-template: auto / 48px minmax(0,1fr) auto; align-items:center; gap:6px; font-size:inherit; }
.compact li b { white-space:nowrap; }
.compact p { margin:0; color:var(--bax-muted); }
</style>
