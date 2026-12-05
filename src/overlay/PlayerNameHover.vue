<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import type { ProfileSummary } from "../shared/bindings/ProfileSummary";
import { commands, useAppStatus, useSnapshot } from "../shared/engine";
import { percent, rating, ratio } from "../shared/format";
import HoverTip from "../shared/HoverTip.vue";
import PlayerRadar from "../shared/PlayerRadar.vue";
import { calibratedAxes, combatAxes, leadingPreference, playerAverages, preferenceAxes, unitPreferenceSections } from "../shared/player-analysis";
import { useRadarBaselines } from "../shared/settings";
import PlayerUnitPreferences from "../main/PlayerUnitPreferences.vue";
import PlayerBadges from "../shared/PlayerBadges.vue";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import type { PlayerRating } from "../shared/usePlayerRatings";
import type { RosterRow } from "../shared/roster";
import type { UnitPreference } from "../shared/bindings/UnitPreference";

const props = defineProps<{ id: number; name: string; profile?: ProfileSummary | null; row?: RosterRow;
  cardPreference?: UnitPreference; cardRating?: PlayerRating }>();
const snapshot = useSnapshot();
const baselines = useRadarBaselines(snapshot);
const preferredClass = computed(() => leadingPreference(props.cardPreference, calibratedAxes(preferenceAxes, baselines.value)));
const status = useAppStatus();
const items = computed(() => status.value?.overlayLocked ? [] : [{ key: "player", title: props.name, detail: "" }]);
const visible = ref(false);
const storedProfile = shallowRef<ProfileSummary | null>(null);
const profile = computed(() => props.profile ?? storedProfile.value);
const profileStatus = ref("");
const archiveStatus = ref("");
async function readOverview(id: number) {
  const { fights } = await commands.playerFights(id);
  return { averages: playerAverages(fights), preferences: unitPreferenceSections(fights) };
}
const overview = shallowRef<Awaited<ReturnType<typeof readOverview>>>();
const averages = computed(() => overview.value?.averages);
// Keep the small aggregate for this roster entry, including an in-flight read on a quick revisit.
let archive: { id: number; revision: number | undefined; result: ReturnType<typeof readOverview> } | undefined;

watch([visible, () => props.id, () => snapshot.value?.archive.seq], ([open, id, revision], _, cleanup) => {
  if (!open) return;
  let current = true;
  cleanup(() => { current = false; });
  storedProfile.value = null;
  profileStatus.value = "";
  if (!props.profile) {
    profileStatus.value = "正在读取排位资料…";
    commands.playerDetail(id).then(detail => {
      if (!current) return;
      storedProfile.value = detail?.profile ?? null;
      profileStatus.value = storedProfile.value ? "" : "暂无排位资料";
    }).catch(() => { if (current) profileStatus.value = "排位资料读取失败"; });
  }
  overview.value = undefined;
  archiveStatus.value = "正在读取本地战报…";
  if (archive?.id !== id || archive.revision !== revision) {
    archive = { id, revision, result: readOverview(id) };
  }
  const request = archive;
  request.result.then(value => {
    if (!current) return;
    overview.value = value;
    archiveStatus.value = "";
  }).catch(() => {
    if (archive === request) archive = undefined;
    if (current) archiveStatus.value = "本地战报读取失败";
  });
});
</script>

<template>
  <HoverTip :items="items" :panel-width="620" @visibility="visible = $event">
    <template #default="{ trigger }"><slot :bind="items.length ? trigger('player') : {}" /></template>
    <template #panel>
      <div class="player-overview">
        <header class="identity"><strong>{{ name }}</strong><small>ID {{ id }}</small></header>
        <PlayerRatingBadge v-if="cardRating" detailed :rating="cardRating" />
        <div v-if="preferredClass" class="class-preference">单位偏好 · {{ preferredClass.label }} {{ preferredClass.percent.toFixed(1) }}%</div>
        <PlayerBadges v-if="row" page="overlay" :row="row" in-card />
        <dl>
          <div><dt>ELO</dt><dd>{{ rating(profile?.rating) }}</dd></div>
          <div><dt>等级</dt><dd>{{ profile?.level ?? "–" }}</dd></div>
          <div><dt>胜率</dt><dd>{{ percent(profile?.ranked?.winRate) }}</dd></div>
          <div><dt>损毁比</dt><dd>{{ ratio(profile?.ranked?.killLossRatio) }}</dd></div>
        </dl>
        <p v-if="!profile && profileStatus" role="status">{{ profileStatus }}</p>
        <p v-if="archiveStatus" role="status">{{ archiveStatus }}</p>
        <div v-else-if="averages" class="radars">
          <PlayerRadar read-only title="作战效能" :axes="combatAxes" :values="averages.combat" :games="averages.games" :efficiency-games="averages.efficiencyGames" />
          <PlayerRadar read-only title="单位偏好" :axes="preferenceAxes" :values="averages.preferences" :games="averages.preferenceGames" />
          <p v-if="!averages.games && !averages.preferenceGames">本地暂无有效排位战报。</p>
          <p v-else-if="Math.min(averages.efficiencyGames, averages.preferenceGames) < 5">部分指标的有效对局不足 5 场。</p>
        </div>
        <div v-if="overview" class="unit-lists">
          <PlayerUnitPreferences compact :sections="overview.preferences" />
        </div>
      </div>
    </template>
  </HoverTip>
</template>

<style scoped>
.player-overview { padding:12px 14px; font-variant-numeric:tabular-nums; }
.identity { display:flex; align-items:baseline; gap:10px; }
.identity strong { font-size:1.28em; overflow-wrap:anywhere; line-height:1.3; }
.identity small { flex:none; margin-left:auto; }
.class-preference { margin-top:4px; color:var(--bax-unit-preference); }
small, dt, p { color:var(--bax-muted); }
dl { display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); margin:10px 0 0; gap:5px; }
dt { font-size:.92em; }
dd { margin:0; font-size:1.38em; line-height:1.3; font-weight:600; }
dl > div:first-child dd { color:var(--bax-accent); }
.radars, .unit-lists { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); column-gap:16px; }
.unit-lists { margin-top:10px; row-gap:8px; }
.radar { margin-top:10px; padding-top:8px; border-top:1px solid var(--bax-border); }
.radar :deep(header) { justify-content:space-between; }
.radar :deep(svg) { height:175px; }
.radar :deep(text) { font-size:calc(14px * var(--bax-font-scale)); }
.radar :deep(tspan) { font-size:calc(13px * var(--bax-font-scale)); fill:var(--bax-soft); }
.radar:nth-child(2) { --bax-data:var(--bax-unit-preference); }
p { margin:8px 0 0; grid-column:1/-1; }
/* 窄侧栏内纵向排列雷达图，共用图例，为下方的偏好排行留出空间。 */
@container (max-width:470px) {
  .player-overview { padding:10px 12px; }
  .radars, .unit-lists { grid-template-columns:minmax(0,1fr); }
  .radar { margin-top:6px; padding-top:6px; }
  .radar :deep(svg) { height:155px; }
  .radar:first-child :deep(.legend) { display:none; }
  /* 剩下的这份图例管两张图，实线用中性色，不跟某一张的配色 */
  .radar:last-child :deep(.legend i:not(.base)) { border-top-color:var(--bax-soft); }
}
</style>
