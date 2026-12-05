<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { UnitClass } from "../shared/bindings/UnitClass";
import type { Team } from "../shared/bindings/Team";
import type { TreeGroup } from "./treemap-layout";
import { compositionGroups, count, mmss, unitClassNames } from "../shared/format";
import { deploymentModels, type DeploymentPlayer } from "./deployment-models";
import AnalysisTreemap from "./AnalysisTreemap.vue";
import TreemapUnitDetail from "./TreemapUnitDetail.vue";

const props = defineProps<{ grouping: "team" | "class"; players: DeploymentPlayer[]; teams: Team[]; teamLabel: (team: Team) => string; teamColor: (team: Team | null) => string; playerColor: (id:number) => string }>();
const selectedClass = ref<UnitClass>();
const selectedTeam = ref<Team | null>();
const playerId = ref<number>();
const unitKey = ref<string>();
const player = computed(() => props.players.find(p => p.id === playerId.value));
const models = computed(() => deploymentModels((player.value?.units ?? [])
  .filter(unit => !selectedClass.value || unit.class === selectedClass.value)));
const model = computed(() => unitKey.value ? models.value.get(unitKey.value) : undefined);
const playerName = (p: DeploymentPlayer) => p.name ?? "ID " + p.id;
const teamName = (t: Team | null) => t ? props.teamLabel(t) : "队伍未知";
const groups = computed<TreeGroup[]>(() => {
  if (player.value) {
    const p = player.value;
    return [{key:String(p.id),color:props.playerColor(p.id),tiles:[...models.value].map(([key,u]) => ({
      key,label:u.unitName,value:u.deployedScore,icon:{id:u.unitId,name:u.unitName,kind:u.class,thumbnail:u.thumbnail},
    }))}];
  }
  if (props.grouping === "class") {
    const kind = selectedClass.value;
    if (kind) {
      return [...new Set([...props.teams, ...props.players.map(p => p.team)])].map(team => ({
        key: team ?? "unknown", label: teamName(team), color: props.teamColor(team),
        tiles: props.players.filter(p => p.team === team).flatMap(p => {
          const share = p.composition.find(c => c.class === kind);
          return share ? [{ key: String(p.id), label: playerName(p), color: props.playerColor(p.id), value: share.value }] : [];
        }),
      }));
    }
    const tiles = compositionGroups.flatMap(group => group.classes.flatMap(kind => {
      const shares = props.players.flatMap(p => p.composition.filter(c => c.class === kind));
      return shares.length ? [{ key: kind, label: unitClassNames[kind], color: group.deploymentColor,
        value: shares.reduce((sum, c) => sum + c.value, 0) }] : [];
    }));
    return [{ key: "classes", color: props.teamColor(null), tiles }];
  }
  const teams = selectedTeam.value !== undefined ? [selectedTeam.value]
    : props.players.some(p => p.team == null) ? [...props.teams,null] : props.teams;
  return teams.map(t => ({
    key:t ?? "unknown",label:teamName(t),color:props.teamColor(t),
    tiles:props.players.filter(p => p.team === t).map(p => ({
      key:String(p.id),label:playerName(p),color:props.playerColor(p.id),value:p.units.reduce((n,u) => n+u.deployedScore,0),
    })),
  }));
});
const path = computed(() => {
  const parts = ["当前筛选"];
  if (selectedClass.value) parts.push(unitClassNames[selectedClass.value]);
  if (selectedTeam.value !== undefined) parts.push(teamName(selectedTeam.value));
  if (player.value) parts.push(playerName(player.value));
  if (model.value) parts.push(model.value.unitName);
  return parts;
});
const points = computed(() => model.value?.deployedScore ?? groups.value.reduce((n,g) => n+g.tiles.reduce((sum,t) => sum+t.value,0),0));
const extra = computed(() => {
  const u = model.value;
  if (!u) return [];
  const time = (s:number|null) => s == null ? "–" : mmss(s*1000);
  return [
    {label:"累计出兵分",value:count(u.deployedScore)+" 分"}, {label:"净投入",value:count(u.value)+" 分"},
    {label:"回收分数",value:count(u.deployedScore-u.value)+" 分"}, {label:"转交队友",value:count(u.transferred)},
    {label:"首次出兵",value:time(u.firstSpawnSecs)}, {label:"末次出兵",value:time(u.lastSpawnSecs)},
  ];
});
function choose(_group:string, key:string) {
  if (player.value) unitKey.value = key;
  else if (props.grouping === "class" && !selectedClass.value) selectedClass.value = key as UnitClass;
  else {
    playerId.value = Number(key);
    if (props.grouping === "team") selectedTeam.value = props.players.find(p => p.id === playerId.value)?.team ?? null;
    unitKey.value = undefined;
  }
}
function navigate(depth: number) {
  if (depth < 3) unitKey.value = undefined;
  if (depth < 2) playerId.value = undefined;
  if (depth < 1) {
    selectedTeam.value = undefined;
    selectedClass.value = undefined;
  }
}
watch(() => props.grouping, () => navigate(0), { flush: "sync" });
// Scope changes can remove the focused player or model while the user is drilled in.
watch(() => props.players, () => {
  if (!props.players.length || (playerId.value != null && !player.value) ||
    (selectedClass.value && !props.players.some(p => p.composition.some(c => c.class === selectedClass.value))) ||
    (selectedTeam.value !== undefined && !props.players.some(p => p.team === selectedTeam.value))) navigate(0);
  else if (unitKey.value && !model.value) unitKey.value = undefined;
});
</script>
<template>
  <div class="drill">
    <AnalysisTreemap :groups="groups" unit="分" label="出兵分数矩形树图" :path="path" :team-view="!player && (grouping === 'team' || !!selectedClass)"
      :view-key="JSON.stringify([grouping,selectedClass,selectedTeam,player?.id,unitKey,path.length])" :detail="!!model" @choose="choose" @navigate="navigate">
      <template #total>{{ count(points) }} 分</template>
      <template #detail><TreemapUnitDetail v-if="player && model" :name="model.unitName" :color="playerColor(player.id)"
        :icon="{id:model.unitId,name:model.unitName,kind:model.class,thumbnail:model.thumbnail}" :activity="model"
        :scope="playerName(player)+' · '+unitClassNames[model.class]+' · 按原出兵者统计'" :extra="extra" /></template>
    </AnalysisTreemap>
    <p v-if="!model">面积按所选玩家和时段的出兵分数计算。{{ player ? "选择型号查看单位详情。" : grouping === "class" && !selectedClass ? "选择单位类型查看玩家。" : "选择玩家查看单位型号。" }}</p>
  </div>
</template>
<style scoped>
p {font-size:calc(12px * var(--bax-font-scale));color:var(--bax-muted);}
</style>
