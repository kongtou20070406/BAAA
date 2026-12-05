<script setup lang="ts">
import PendingNames from "../shared/PendingNames.vue";
import { rosterGroups, type RosterRow } from "../shared/roster";
import { computed, reactive, ref, watch } from "vue";

import { commands, errorText, useSnapshot } from "../shared/engine";
import {
  minutes,
  mmss,
  percent,
  phaseNames,
  rating,
  ratio,
} from "../shared/format";
import { useNow } from "../shared/useNow";
import { openMatch, openPlayer, openPlayerSearch } from "./navigation";
import SpecIcon from "../shared/SpecIcon.vue";
import PlayerBadges from "../shared/PlayerBadges.vue";
import UnitPreferenceBadge from "../shared/UnitPreferenceBadge.vue";
import { usePlayerValues } from "../shared/usePlayerValues";
import { useCurrentReport } from "../shared/useCurrentReport";
import { matchSpecs, rosterSummary, waitingSummary } from "../shared/match-presentation";
import LogDirectory from "./LogDirectory.vue";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import { usePlayerRatings } from "../shared/usePlayerRatings";
import { shown } from "../shared/player-display";
import ThreatDeckCard from "../shared/ThreatDeckCard.vue";
import MapBriefCard from "../shared/MapBriefCard.vue";
import { inferLiveMapLayout } from "../shared/map-brief";
import { useBattle } from "../shared/battle";
import UnitLookupPanel from "../shared/UnitLookupPanel.vue";

const tacticalTab = ref<"threat" | "map" | "lookup">("threat");

const snapshot = useSnapshot();
const now = useNow(1000);
const current = computed(() => snapshot.value?.current ?? null);
const replay = computed(() => snapshot.value?.replay ?? null);
const battle = useBattle();
const mapBriefLayout = computed(() => inferLiveMapLayout(snapshot.value));
const mapBriefHudActive = computed(() => !!replay.value
  || current.value?.phase === "deployment" || current.value?.phase === "inBattle");
const { report, failure: reportFailure } = useCurrentReport(snapshot);
const mapBriefReplayReport = computed(() => report.value?.matchId === replay.value?.matchId ? report.value : null);
const mapBriefMap = computed(() => replay.value
  ? replay.value.map ?? mapBriefReplayReport.value?.map : current.value?.map);
const mapBriefTeam = computed(() => replay.value
  ? replay.value.players.find(p => p.id === snapshot.value?.selfId)?.team ?? mapBriefReplayReport.value?.selfTeam
  : current.value?.selfTeam);
const specsFor = (p: RosterRow) => matchSpecs(p, current.value, report.value);
const message = ref<string | null>(null);
const refreshing = ref(false);
const expandedPlayers = reactive(new Set<string>());
watch(() => current.value?.matchId, () => expandedPlayers.clear());

function toggleStats(key: string) {
  if (expandedPlayers.has(key)) expandedPlayers.delete(key);
  else expandedPlayers.add(key);
}

const groups = computed(() => rosterGroups(current.value).map(g => ({
  ...g,
  specHeading: current.value?.phase === 'ended' && current.value.mode !== 'custom' && current.value.mode !== 'pve'
    && (!report.value || report.value.mode === 'ranked') && g.key !== 'spectators' ? '本局专精' : null,
  title: !current.value?.rosterKnown || g.key === 'spectators' ? `${g.title} · ${g.count} 人` : `${g.title} · ${g.count} 人　均分 ${rating(g.averageValue)}（${g.rated} 人有分）`,
})));

const tables = computed(() => {
  if (current.value?.rosterKnown) return groups.value.map(g => ({ key: g.key, title: g.title, specHeading: g.specHeading, groups: [g] }));
  return groups.value.length ? [{ key: 'pending', title: '', specHeading: null, groups: groups.value }] : [];
});

const clockLine = computed(() => {
  const m = current.value;
  if (!m?.clock) return m?.rejoined ? "重连进入，没有计时基准，可以在“提醒与计时”里手动校准" : "";
  if (m.phase === "ended") return "";
  const elapsed = now.value - m.clock.startAt;
  return elapsed < 0 ? `距开局 ${mmss(-elapsed)}` : `已开局 ${mmss(elapsed)}`;
});
const preferences = usePlayerValues(() => shown(snapshot.value, "match", "unitPreference")
  ? groups.value.flatMap(group => group.players.map(p => p.id)) : [], commands.unitPreferences);
const playerRatings = usePlayerRatings("match", () => groups.value.flatMap(group => group.players.map(p => p.id)),
  // 评级用到生涯统计：名单上的资料陆续取回后重算。
  () => current.value?.players.map(p => p.profileFetchedAt ?? 0).join(","));

async function refresh() {
  message.value = null;
  refreshing.value = true;
  try {
    await commands.refreshPlayers();
  } catch (error) {
    message.value = errorText(error);
  } finally {
    refreshing.value = false;
  }
}
</script>

<template>
  <section v-if="current" class="card">
    <div class="row head">
      <h2>比赛 {{ current.matchId }}</h2>
      <span class="tag">{{ phaseNames[current.phase] }}</span>
      <span v-if="current.rejoined" class="tag">重连</span>
      <span v-if="current.connection !== 'connected'" class="tag warn">
        {{ current.connection === "reconnecting" ? "重连中" : "已断开" }}
      </span>
      <span v-if="current.map" class="hint">{{ current.map }}</span>
      <span class="hint">{{ rosterSummary(current, report) || waitingSummary(current) }}</span>
      <span class="hint">{{ clockLine }}</span>
      <button class="refresh" :disabled="refreshing" @click="refresh">刷新资料</button>
    </div>
    <p v-if="message || reportFailure" class="error">{{ message || reportFailure }}</p>
    <p v-if="current.phase === 'ended'" class="hint">
      <template v-if="report || snapshot?.archive.lastArchived === current.matchId">
        战报已归档：<a href="#" @click.prevent="openMatch(current.matchId)">查看本场战报</a>
      </template>
      <template v-else>比赛已结束。BATrace 收录战报后会自动归档，通常要几分钟：<a href="#" @click.prevent="openMatch(current.matchId)">比赛记录</a></template>
    </p>

    <PendingNames :match="current" />
    <div v-for="table in tables" :key="table.key" class="group">
      <h3 v-if="table.title">{{ table.title }}</h3>
      <div class="roster-table"><table>
        <colgroup>
          <col />
          <col class="c-specs" />
          <col class="c-elo" />
          <col class="c-level" />
          <col class="c-rate" />
          <col class="c-met" />
          <col class="c-action" />
        </colgroup>
        <thead>
          <tr>
            <th class="left" :colspan="table.specHeading ? 1 : 2">玩家</th>
            <th v-if="table.specHeading" class="spec-heading">{{ table.specHeading }}</th>
            <th>ELO</th>
            <th>等级</th>
            <th>胜率</th>
            <th>以前同场</th>
            <th>排位统计</th>
          </tr>
        </thead>
        <tbody v-for="group in table.groups" :key="group.key">
          <tr v-if="!current.rosterKnown"><th class="pending-group" colspan="7" scope="rowgroup">{{ group.title }}</th></tr>
          <template v-for="p in group.players" :key="p.key">
            <tr :class="{ self: p.isSelf }">
              <td class="left" :colspan="group.specHeading ? 1 : 2">
                <div class="name-line">
                  <a class="name" href="#" title="打开玩家档案" @click.prevent="openPlayer(p.id)">{{ p.name }}</a>
                  <UnitPreferenceBadge :preference="preferences[p.id]" />
                  <PlayerBadges page="match" :row="p" />
                  <PlayerRatingBadge :rating="playerRatings[p.id]" />
                </div>
                <div v-if="p.logName && p.logName !== p.name" class="hint">{{ p.logName }}</div>
                <div v-if="p.note" class="note" :title="p.note">✎ {{ p.note }}</div>
              </td>
              <td v-if="group.specHeading"><span class="specs"><SpecIcon v-for="spec in specsFor(p)" :key="spec.ids[0]" :id="spec.ids[0]!" :label="spec.name" /><span v-if="!specsFor(p).length" class="hint" :title="current.phase === 'ended' && p.team !== 'spectators' ? (report ? '本场战报尚不能确定专精组合' : '等待本场战报') : ''">–</span></span></td>
              <td class="num strong">{{ rating(p.profile?.rating) }}</td>
              <td class="num">{{ p.displayLevel ?? '–' }}</td>
              <td class="num">{{ percent(p.profile?.ranked?.winRate) }}</td>
              <td class="num">
                {{ p.encounters.total }} 次
                <div v-if="p.encounters.total" class="hint">友 {{ p.encounters.asTeammate }} / 敌 {{ p.encounters.asOpponent }}</div>
              </td>
              <td>
                <button class="stats-toggle" :aria-label="`${expandedPlayers.has(p.key) ? '收起' : '展开'} ${p.name} 的排位统计`"
                  :aria-expanded="expandedPlayers.has(p.key)" :aria-controls="expandedPlayers.has(p.key) ? `stats-${p.key}` : undefined"
                  @click="toggleStats(p.key)">{{ expandedPlayers.has(p.key) ? '收起' : '展开' }}</button>
              </td>
            </tr>
            <tr v-if="expandedPlayers.has(p.key)" :id="`stats-${p.key}`">
              <td colspan="7" class="details">
                <dl>
                  <div><dt>排名</dt><dd>{{ p.profile?.rank ?? '–' }}</dd></div>
                  <div><dt>排位场次</dt><dd>{{ p.profile?.ratingGames ?? '–' }}</dd></div>
                  <div><dt>离场</dt><dd>{{ p.profile?.ranked?.leaves ?? '–' }}</dd></div>
                  <div><dt>损毁比</dt><dd>{{ ratio(p.profile?.ranked?.killLossRatio) }}</dd></div>
                  <div><dt>价值比</dt><dd>{{ ratio(p.profile?.ranked?.costRatio) }}</dd></div>
                  <div><dt>场均时长</dt><dd>{{ minutes(p.profile?.ranked?.averageMinutes) }}</dd></div>
                </dl>
              </td>
            </tr>
          </template>
        </tbody>
      </table></div>
    </div>
    <p v-if="expandedPlayers.size" class="hint">损毁比与价值比均为排位累计击毁 ÷ 损失，分别按数量和价值计算。</p>
  </section>
  <section v-else class="card">
    <h2>当前对局</h2>
    <template v-if="snapshot">
      <p>等待进入对局</p>
      <button class="player-search" @click="openPlayerSearch">在 BATrace 搜索玩家</button>
    </template>
    <LogDirectory />
  </section>

  <section class="card tactical-card">
    <div class="row head tactical-head">
      <h2>战术速查工作台</h2>
      <div class="tactical-tabs" role="tablist">
        <button type="button" role="tab" :aria-selected="tacticalTab === 'threat'" :class="{ primary: tacticalTab === 'threat' }" @click="tacticalTab = 'threat'">专精威胁与卡组</button>
        <button type="button" role="tab" :aria-selected="tacticalTab === 'map'" :class="{ primary: tacticalTab === 'map' }" @click="tacticalTab = 'map'">22 图点位与高程</button>
        <button type="button" role="tab" :aria-selected="tacticalTab === 'lookup'" :class="{ primary: tacticalTab === 'lookup' }" @click="tacticalTab = 'lookup'">1.3.0 光学互见</button>
      </div>
      <span class="hint">悬浮窗快捷键：Ctrl+Alt+U 查兵 · Ctrl+Alt+M 地图 · Ctrl+Alt+R 防 SEAD 节拍</span>
    </div>
    <ThreatDeckCard v-if="tacticalTab === 'threat'" :match="current" />
    <MapBriefCard v-else-if="tacticalTab === 'map'" :key="replay ? `replay-${replay.matchId}` : current?.matchId" :map-name="mapBriefMap"
      :self-team="mapBriefTeam" :hud-active="mapBriefHudActive" :live-layout="mapBriefLayout"
      :battle="mapBriefHudActive ? battle : null" />
    <UnitLookupPanel v-else />
  </section>
</template>

<style scoped>
.player-search { margin-bottom: 12px; }
.tactical-card { margin-top: calc(14px * var(--bax-density)); display: grid; gap: 10px; }
.tactical-head { flex-wrap: wrap; gap: 8px 12px; }
.tactical-tabs { display: flex; flex-wrap: wrap; gap: 6px; }
.head h2 {
  margin: 0;
}
.roster-table { overflow-x: auto; scrollbar-color: var(--bax-faint) var(--bax-surface); }
.c-elo, .c-rate { width: 4.8em; }
.c-level { width: 3.8em; }
.c-specs { width: 16%; }
.c-action { width: 5.4em; }
.pending-group { text-align:left; color:var(--bax-muted); font-weight:500; background:var(--bax-surface-2); }
.spec-heading { text-align: center; }
.specs { display: flex; align-items: center; justify-content: center; gap: 4px; flex-wrap: wrap; }
.stats-toggle { padding: 3px 6px; }
.details { text-align: left; background: var(--bax-surface-2); }
.details dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(7em, 1fr)); gap: 8px; margin: 4px 0 8px; }
.details dt { color: var(--bax-muted); }
.details dd { margin: 2px 0; font-variant-numeric: tabular-nums; }
.hint a { color: var(--bax-link); text-underline-offset: 3px; }

.tag {
  padding: 1px 8px;
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  font-size: calc(12px * var(--bax-font-scale));
}

.tag.warn {
  color: var(--bax-warn);
}

.refresh {
  margin-left: auto;
}

/* 为数值列保留宽度，在窄窗口内横向滚动。 */
table {
  width: 100%;
  min-width: 38em;
  table-layout: fixed;
  border-collapse: collapse;
  font-size: calc(13px * var(--bax-font-scale));
}

.c-met {
  width: 17%;
}

.name-line { display: flex; flex-wrap: wrap; align-items: center; gap: 2px 5px; }
td.left .name {
  min-width: 0;
  white-space: nowrap;
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  color: inherit;
  text-decoration: none;
}

td.left .name:hover {
  color: var(--bax-accent-text);
  text-decoration: underline;
}

.note {
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-warn);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

th,
td {
  padding: calc(5px * var(--bax-density)) 8px;
  text-align: right;
  overflow-wrap: anywhere;
  border-bottom: 1px solid var(--bax-border);
}

th {
  font-weight: 500;
  color: var(--bax-muted);
  font-size: calc(12px * var(--bax-font-scale));
}

.left {
  text-align: left;
}

td.left {
  white-space: normal;
}

tr.self {
  background: var(--bax-self-bg);
}

tr.self > td:first-child {
  box-shadow: inset 2px 0 0 var(--bax-self-edge);
}

.strong {
  font-weight: 600;
}

</style>
