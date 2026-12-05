<script setup lang="ts">
import type { MatchView } from "./bindings/MatchView";
import type { NameStatus } from "./bindings/NameStatus";

defineProps<{ match: MatchView }>();
const labels: Record<NameStatus, string> = {
  searching: "查询中", missing: "未找到", unavailable: "查询失败",
};
</script>

<template>
  <ul v-if="!match.rosterKnown && match.connection === 'connected' && match.phase !== 'ended' && Object.keys(match.pendingNames).length" class="pending-names" aria-label="查询中的连接昵称">
    <template v-for="name in match.connectingNames" :key="name">
      <li v-if="match.pendingNames[name]"><span>{{ name }}</span><small>{{ labels[match.pendingNames[name]!] }}</small></li>
    </template>
  </ul>
</template>

<style scoped>
.pending-names { display:flex; flex-wrap:wrap; gap:4px 14px; padding:0; margin:6px 0; list-style:none; }
.pending-names li { display:flex; align-items:baseline; gap:5px; min-width:0; overflow-wrap:anywhere; }
.pending-names small { color:var(--bax-muted); white-space:nowrap; }
</style>
