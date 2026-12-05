<script setup lang="ts">
import { computed } from "vue";
import type { MatchReportView } from "../shared/bindings/MatchReportView";
import type { ReplayMatch } from "../shared/bindings/ReplayMatch";
import type { Team } from "../shared/bindings/Team";
import { commands, useSnapshot } from "../shared/engine";
import { matchModeNames } from "../shared/match-presentation";
import { rating } from "../shared/format";
import { displaySettings, placement } from "../shared/player-display";
import { usePlayerValues } from "../shared/usePlayerValues";
import UnitPreferenceBadge from "../shared/UnitPreferenceBadge.vue";
import SpecIcon from "../shared/SpecIcon.vue";
import PlayerNameHover from "./PlayerNameHover.vue";

const props = defineProps<{ replay: ReplayMatch; report: MatchReportView | null; selfId: number | null; expanded: boolean }>();
defineEmits<{ player: [id: number] }>();
const snapshot = useSnapshot();
const archived = computed(() => props.report?.matchId === props.replay.matchId ? props.report : null);
const ratings = computed(() => new Map(archived.value?.analysis?.players.map(p => [p.id, p]) ?? []));
const hasRating = computed(() => [...ratings.value.values()].some(p => p.oldRating != null));
const preferencePlace = computed(() => placement(displaySettings(snapshot.value), "overlay", "unitPreference"));
const preferences = usePlayerValues(() => preferencePlace.value !== "hidden"
  ? props.replay.players.map(p => p.id) : [], commands.unitPreferences);
const selfTeam = computed(() => props.replay.players.find(p => p.id === props.selfId)?.team);
const groups = computed(() => {
  const order: Team[] = selfTeam.value === "bravo" ? ["bravo", "alpha", "spectators"] : ["alpha", "bravo", "spectators"];
  return order.map(team => ({
    team, title: team === "spectators" ? "旁观者" : selfTeam.value === "alpha" || selfTeam.value === "bravo"
      ? team === selfTeam.value ? "我方" : "敌方" : team === "alpha" ? "Alpha" : "Bravo",
    players: props.replay.players.filter(p => p.team === team),
  })).filter(g => g.players.length);
});
const size = computed(() => {
  const count = (team: Team) => props.replay.players.filter(p => p.team === team).length;
  return `${count("alpha")} v ${count("bravo")}`;
});
</script>

<template>
  <section class="replay-roster" aria-label="回放名单">
    <div class="summary"><span>{{ archived ? matchModeNames[archived.mode] + " · " : "" }}{{ size }}</span>
      <span v-if="expanded && hasRating">赛前 ELO</span>
    </div>
    <template v-if="expanded">
      <div v-for="g in groups" :key="g.team" class="group">
        <div class="team-title">{{ g.title }} <small>{{ g.players.length }} 人</small></div>
        <ul>
          <li v-for="p in g.players" :key="p.id" :class="{ self: p.id === selfId }">
            <PlayerNameHover :id="p.id" :name="p.name || ratings.get(p.id)?.name || `ID ${p.id}`"
              :card-preference="preferencePlace === 'hover' ? preferences[p.id] : undefined" v-slot="{ bind }">
              <a v-bind="bind" :href="`https://dash.batrace.top/player/${p.id}`" @click.prevent="$emit('player', p.id)">{{ p.name || ratings.get(p.id)?.name || `ID ${p.id}` }}</a>
            </PlayerNameHover>
            <UnitPreferenceBadge v-if="preferencePlace === 'row'" :preference="preferences[p.id]" />
            <span class="specs"><SpecIcon v-for="spec in archived?.specs[p.id]" :key="spec.ids.join('-')" :id="spec.ids[0]!" :label="spec.name" /></span>
            <span v-if="hasRating" class="elo">{{ rating(ratings.get(p.id)?.oldRating) }}</span>
          </li>
        </ul>
      </div>
    </template>
  </section>
</template>

<style scoped>
.summary,.team-title { display:flex; align-items:baseline; gap:6px; }
.summary { justify-content:space-between; color:var(--bax-muted); font-size:11px; }
.group { margin-top:6px; }
.team-title { padding-bottom:2px; border-bottom:1px solid var(--bax-border); font-weight:600; }
.team-title small { font-weight:400; color:var(--bax-muted); }
ul { list-style:none; padding:0; margin:2px 0 0; }
li { display:flex; align-items:center; gap:4px; padding:2px; min-width:0; }
.self { background:var(--bax-self-bg); box-shadow:inset 2px 0 0 var(--bax-self-edge); }
a { color:inherit; min-width:0; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; text-decoration-color:var(--bax-faint); }
.specs { display:flex; margin-left:auto; gap:2px; }
.specs :deep(img) { width:18px; height:18px; }
.elo { min-width:3.4em; text-align:right; font-variant-numeric:tabular-nums; font-weight:600; }
</style>
