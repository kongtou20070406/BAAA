<script setup lang="ts">
// 一场比赛的战后分析。数据在 Rust 里统计好（bax-core::report），这里只负责画。
import type { EChartsCoreOption } from "echarts/core";
import { computed, defineAsyncComponent, nextTick, ref, shallowRef, useId, watch } from "vue";

import type { HistoryRow } from "../shared/bindings/HistoryRow";
import type { MatchReportView } from "../shared/bindings/MatchReportView";
import type { ReplaySceneFile } from "../shared/bindings/ReplaySceneFile";
import PlayerClassBars, { type ClassBarRow } from "./PlayerClassBars.vue";
import type { PlayerReport } from "../shared/bindings/PlayerReport";
import type { ScenePlayer } from "../shared/bindings/ScenePlayer";
import type { Team } from "../shared/bindings/Team";
import { archivedReplay, commands, errorText, useSnapshot } from "../shared/engine";
import { colors, axisCommon, tooltipCommon, escapeChartText, useReportPalette } from "./report-chart";
import { reportPalette } from "../shared/report-player-colors";
import {
  count,
  mmss,
  rating,
  ratio,
  teamNames,
  unitClassNames,
} from "../shared/format";
import EChart from "./EChart.vue";
import HistoryLogToolbar from "./HistoryLogToolbar.vue";
import MatchTag from "../shared/MatchTag.vue";
import SupplyAnalysis from "./SupplyAnalysis.vue";
import SortieExplorer from "./SortieExplorer.vue";
import { openPlayer } from "./navigation";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import { usePlayerRatings } from "../shared/usePlayerRatings";
import UnitPreferenceBadge from "../shared/UnitPreferenceBadge.vue";
import { usePlayerValues } from "../shared/usePlayerValues";
import { shown } from "../shared/player-display";
import { matchModeNames } from "../shared/match-presentation";
import ReplayUnitList from "./ReplayUnitList.vue";
import { prepareScene } from "../replay/scene";
import {
  analyzeReplaySelfCoaching,
  loadAuditTerrain,
  type ReplayJumpTarget,
  type ReplaySelfAudit,
} from "./replay-audit";
// 回放查看器带着 three.js，打开有回放的比赛时才加载
const MatchReplayView = defineAsyncComponent(() => import("./MatchReplayView.vue"));
import { replayPlayerName, useMatchReplay } from "./useMatchReplay";

const props = defineProps<{ id: number; perspectiveId?: number; previewMap?: string | null; row?: HistoryRow | null }>();
const emit = defineEmits<{ requested: [] }>();

const snapshot = useSnapshot();
const view = ref<MatchReportView | null>(null);
const preferences = usePlayerValues(() => shown(snapshot.value, "history", "unitPreference")
  ? view.value?.analysis?.players.map(p => p.id) ?? [] : [], commands.unitPreferences);
const playerRatings = usePlayerRatings("history", () => view.value?.analysis?.players.map(p => p.id) ?? []);
const loading = ref(false);
const failure = ref<string | null>(null);
const expanded = ref<number | null>(null);
const requesting = ref(false);
const selectedRange = ref<[number, number] | null>(null);

const isCancelled = () => props.row?.report.state === "cancelled";
const { replay, destructions, listLoading, listError, loadDestructions, busy: replayBusy, error: replayError, read: readReplay, reveal: revealReplay, byPlayer: replayPlayers, targets } =
  useMatchReplay(() => isCancelled() ? null : props.id);
const replayPrefix = useId();
const replayOpen = ref(false);
const replayViewRef = ref<{ seekTo: (t: number, unitId?: number | null, visionTeam?: "off" | "alpha" | "bravo" | "both") => void } | null>(null);
const replayAnchor = ref<HTMLElement | null>(null);
const replayRoster = shallowRef<ScenePlayer[]>([]);
const replaySceneCache = shallowRef<ReplaySceneFile | null>(null);
const pendingJump = ref<ReplayJumpTarget | null>(null);
let jumpSeq = 0;
const auditOpen = ref(false);
const auditLoading = ref(false);
const auditError = ref<string | null>(null);
const audit = shallowRef<ReplaySelfAudit | null>(null);
const replayExpanded = ref(new Set<number>());
watch([() => props.id, isCancelled], () => {
  replayOpen.value = false;
  replayRoster.value = [];
  replaySceneCache.value = null;
  pendingJump.value = null;
  auditOpen.value = false;
  auditLoading.value = false;
  auditError.value = null;
  audit.value = null;
  replayExpanded.value.clear();
}, { flush: "sync" });

let auditRunSeq = 0;
async function runAuditOnScene(sceneFile: ReplaySceneFile) {
  const seq = ++auditRunSeq;
  const prepared = prepareScene(sceneFile);
  const terrain = await loadAuditTerrain(sceneFile.map);
  if (seq !== auditRunSeq) return;
  audit.value = analyzeReplaySelfCoaching(
    prepared,
    props.perspectiveId ?? localId.value,
    terrain ?? undefined,
  );
}
function onReplaySceneLoaded(sceneFile: ReplaySceneFile) {
  replaySceneCache.value = sceneFile;
  if (auditOpen.value) void runAuditOnScene(sceneFile);
}
async function toggleAudit() {
  auditOpen.value = !auditOpen.value;
  if (!auditOpen.value) return;
  if (replaySceneCache.value) {
    auditLoading.value = true;
    try {
      await runAuditOnScene(replaySceneCache.value);
    } finally {
      auditLoading.value = false;
    }
    return;
  }
  const matchId = replay.value?.matchId ?? props.id;
  auditLoading.value = true;
  auditError.value = null;
  try {
    const sceneFile = await commands.replayScene(matchId);
    if (!sceneFile) {
      auditError.value = "本机尚未载入该场回放，请先点击“展开回放”或“下载/选择本机回放”。";
      return;
    }
    replaySceneCache.value = sceneFile;
    await runAuditOnScene(sceneFile);
  } catch (error) {
    auditError.value = errorText(error);
  } finally {
    auditLoading.value = false;
  }
}

// 响应式消费 pendingJump：彻底移除 3s 轮询，不论异步组件与本地回放耗时多久均保证精准送达 MatchReplayView
watch([replayViewRef, pendingJump], ([viewRef, target]) => {
  if (!viewRef?.seekTo || !target) return;
  viewRef.seekTo(target.t, target.unitId, target.visionTeam);
  pendingJump.value = null;
}, { flush: "post" });

async function jumpToReplayMoment(t: number, unitId: number | null, visionTeam: "alpha" | "bravo") {
  auditError.value = null;
  pendingJump.value = { t, unitId, visionTeam, seq: ++jumpSeq };
  if (!replayOpen.value) {
    replayOpen.value = true;
  }
  if (!replay.value) {
    await readReplay("local");
  }
  await nextTick();
  replayAnchor.value?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  if (!replay.value) {
    auditError.value = "本机未找到本场回放文件，无法自动跳转；请先点击“下载本场回放”或“选择本机回放…”。";
    pendingJump.value = null;
  }
}
function toggleReplay() {
  replayOpen.value = !replayOpen.value;
  if (replayOpen.value && !replay.value) void readReplay("local");
}
function toggleReplayPlayer(id: number) {
  if (!destructions.value) return;
  if (replayExpanded.value.has(id)) replayExpanded.value.delete(id);
  else replayExpanded.value.add(id);
}

let loadRevision = 0;
async function load(refreshDestructions = true) {
  const revision = ++loadRevision;
  if (isCancelled()) { view.value = null; loading.value = false; return; }
  const id = props.id;
  if (refreshDestructions) void loadDestructions();
  loading.value = true;
  failure.value = null;
  try {
    const result = await commands.matchReport(id);
    if (revision === loadRevision && props.id === id && !isCancelled()) view.value = result;
  } catch (error) {
    if (revision === loadRevision) failure.value = errorText(error);
  } finally {
    if (revision === loadRevision) loading.value = false;
  }
}

watch(
  [() => props.id, () => props.row?.report.state],
  () => {
    view.value = null;
    expanded.value = null;
    selectedRange.value = null;
    void load();
  },
  { immediate: true },
);
watch(destructions, list => {
  if (list && "updatedUnitValues" in list && list.updatedUnitValues && list.matchId === props.id) void load(false);
});
// 归档情况变了（新战报、单位目录更新）就重新读
watch(archivedReplay, (file) => {
  if (file?.matchId === props.id) void load();
});
watch(
  () => snapshot.value?.archive.seq,
  () => void load(),
);

async function requestNow() {
  if (props.row?.report.state === "cancelled") return;
  requesting.value = true;
  try {
    await commands.fetchReport(props.id);
    emit("requested");
  } catch (error) {
    failure.value = errorText(error);
  } finally {
    requesting.value = false;
  }
}

// ------------------------------------------------------------ 队伍与颜色

const localId = computed(() => view.value?.selfId ?? snapshot.value?.selfId ?? null);
function teamOf(id: number | null) {
  return view.value?.analysis?.players.find(p => p.id === id)?.team ?? replayRoster.value.find(p => p.id === id)?.team ?? null;
}
const selfTeam = computed(() => props.perspectiveId != null ? teamOf(props.perspectiveId) : teamOf(localId.value) ?? view.value?.selfTeam ?? null);

/** 本方在前。 */
const teamOrder = computed<Team[]>(() => (selfTeam.value === "bravo" ? ["bravo", "alpha"] : ["alpha", "bravo"]));

function teamLabel(team: Team): string {
  const mine = selfTeam.value;
  if (props.perspectiveId != null && (mine === "alpha" || mine === "bravo")) return team === mine ? `玩家所在队（${teamNames[team]}）` : `对手（${teamNames[team]}）`;
  if (mine === "alpha" || mine === "bravo") return team === mine ? `本方（${teamNames[team]}）` : `对方（${teamNames[team]}）`;
  return teamNames[team];
}

const { palette, customEnabled } = useReportPalette();
function teamColor(team: Team | null): string {
  if (team !== "alpha" && team !== "bravo") return colors.value.muted;
  const mine = selfTeam.value;
  if (customEnabled.value && (mine === "alpha" || mine === "bravo")) return team === mine ? colors.value.friend : colors.value.foe;
  return colors.value[team];
}

const players = computed<PlayerReport[]>(() => {
  const v = view.value;
  if (!v?.analysis) return [];
  const order = teamOrder.value;
  return [...v.analysis.players].sort(
    (a, b) => order.indexOf(a.team ?? "spectators") - order.indexOf(b.team ?? "spectators"),
  );
});

const scoreboard = computed(() => players.value
  .map(p => ({ ...p, delta: view.value?.mode === "ranked" ? eloDelta(p) : "" }))
  .sort((a, b) => (b.destructionScore ?? -1) - (a.destructionScore ?? -1)));

const replayPalette = computed(() => reportPalette(players.value, localId.value,
  teamOf(localId.value) ?? selfTeam.value, customEnabled.value ? palette.value : null, { alpha: teamColor("alpha"), bravo: teamColor("bravo") }));
const playerColors = computed(() => replayPalette.value.stylesFor(players.value));
function playerColor(id: number): string {
  return playerColors.value.get(id)?.color ?? colors.value.muted;
}

const extraReplayPlayers = computed(() => {
  const displayed = new Set(players.value.filter(p => p.team === "alpha" || p.team === "bravo").map(p => p.id));
  return destructions.value?.players.filter(p => p.id == null || !displayed.has(p.id)) ?? [];
});

function name(p: Pick<PlayerReport, "name" | "id">): string {
  return p.name ?? `ID ${p.id}`;
}



const result = computed(() => {
  const v = view.value;
  const mine = selfTeam.value;
  if (!v?.analysis?.winner || (mine !== "alpha" && mine !== "bravo")) return null;
  return v.analysis.winner === mine ? "胜" : "负";
});

function date(at: number | null | undefined): string {
  if (at == null) return "–";
  return new Date(at).toLocaleString("zh-CN", { hour12: false, month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" });
}

function eloDelta(p: PlayerReport): string {
  if (p.oldRating == null || p.newRating == null) return "";
  const d = Math.round(p.newRating - p.oldRating);
  return d > 0 ? `+${d}` : String(d);
}

// ------------------------------------------------------------ 图表

function cumulativeValues(values: number[]): [number, number][] {
  const points: [number, number][] = [[0, 0]];
  let total = 0;
  values.forEach((value, index) => {
    total += value;
    points.push([index + 1, total]);
  });
  return points;
}

const curveKeys = computed(() => teamOrder.value.flatMap(team =>
  (["净出兵", "损失"] as const).map(metric => ({name:`${teamNames[team]} ${metric}`, team, loss:metric === "损失"}))));
const hiddenCurves = ref<string[]>([]);
function toggleCurve(key: string) {
  hiddenCurves.value = hiddenCurves.value.includes(key)
    ? hiddenCurves.value.filter(name => name !== key) : [...hiddenCurves.value, key];
}

const curveOption = computed<EChartsCoreOption | null>(() => {
  const v = view.value;
  if (!v?.analysis) return null;
  const { minutes, teams, sorties, players } = v.analysis;
  const ownerTeam = new Map(players.map(p => [p.id, p.team]));
  const series = teamOrder.value.flatMap(team => {
    const deployed = teams.find(t => t.team === team)?.valueByMinute ?? [];
    const lost = Array<number>(minutes).fill(0);
    for (const sortie of sorties) {
      if (sortie.refunded || sortie.deathSecs == null || ownerTeam.get(sortie.player) !== team) continue;
      const minute = Math.min(Math.floor(sortie.deathSecs / 60), minutes - 1);
      lost[minute] += sortie.cost;
    }
    const line = { type:"line", showSymbol:false, color:teamColor(team), emphasis:{focus:"series"} };
    return [
      { ...line, name:`${teamNames[team]} 净出兵`, data:cumulativeValues(deployed), lineStyle:{width:2} },
      { ...line, name:`${teamNames[team]} 损失`, data:cumulativeValues(lost), lineStyle:{width:2,type:"dashed"} },
    ];
  });
  return {
    animation:false,
    grid:{left:56,right:24,top:12,bottom:28},
    tooltip: {
      ...tooltipCommon.value,
      trigger: "axis",
      axisPointer: { type: "line", lineStyle: { color: colors.value.faint } },
      formatter: (items: { seriesName: string; value: [number, number]; color: string }[]) => {
        if (!items.length) return "";
        const head = `开局后第 ${items[0].value[0]} 分钟末`;
        const rows = items.map((i) => `<span style="color:${i.color}">■</span> ${escapeChartText(i.seriesName)}　${count(i.value[1])}`);
        return [head, ...rows].join("<br>");
      },
    },
    xAxis: { type: "value", min: 0, max: v.analysis.minutes, minInterval: 1, ...axisCommon.value, splitLine: { show: false }, axisLabel: { ...axisCommon.value.axisLabel, formatter: "{value} 分" } },
    yAxis: { type: "value", ...axisCommon.value },
    series: series.filter(line => !hiddenCurves.value.includes(line.name)).map((line, index) => {
      const range = selectedRange.value;
      if (index || !range) return line;
      if (range[0] === range[1]) return { ...line, markLine: { silent:true, symbol:"none", label:{show:false},
        lineStyle:{ color:colors.value.fg, width:1 }, data:[{xAxis:range[0] / 60}] } };
      return { ...line, markArea: { silent:true, itemStyle:{color:colors.value.fg, opacity:0.05},
        data:[[{xAxis:range[0] / 60}, {xAxis:range[1] / 60}]] } };
    }),
  };
});

/** 每人的兵种构成。 */
const compositionMetrics = {
  value: { name: "出兵价值", hint: "累计每次出兵的单位价格，包含后来回收的单位。" },
  lossValue: { name: "损失价值", hint: "累计已阵亡且未回收单位的价格，按原出兵玩家归属。" },
  destructionScore: { name: "摧毁", hint: "按出兵者和兵种累计战报 meta 中击毁敌方单位的价值。" },
  count: { name: "出兵次数", hint: "每次出兵分别计数，重复返场单独计次。" },
};
const compositionMetric = ref<keyof typeof compositionMetrics>("value");
const priceHint = computed(() => {
  const estimated = view.value?.analysis?.estimatedUnitCount ?? 0;
  return estimated ? `有 ${count(estimated)} 次出兵缺少实际价格，按目录基础价估算。` : "使用回放或战报记录的逐次出兵价格。";
});
const compositionOptions = Object.entries(compositionMetrics).map(([value, metric]) => ({ value, label: metric.name }));
const compositionRows = computed<ClassBarRow[]>(() => {
  const metric = compositionMetric.value === "value" ? "deployedScore" : compositionMetric.value;
  if (metric === "destructionScore") {
    return players.value.flatMap(p => {
      const known = p.units.reduce((n, u) => n + u.scoredDeployments.length, 0);
      if (!known) return [];
      return [{ id: p.id, name: name(p), team: p.team,
        note: known < p.sorties ? `已核对 ${known} / ${p.sorties} 次出兵。` : undefined,
        models: p.units.filter(u => u.scoredDeployments.length).map(u => ({
          id: u.unitId, name: u.unitName, kind: u.class,
          value: u.scoredDeployments.reduce((sum, s) => sum + s.destructionScore, 0),
        })) }];
    });
  }
  return players.value.map(p => ({
    id: p.id, name: name(p), team: p.team,
    models: p.units.map(u => ({ id:u.unitId, name:u.unitName, kind:u.class, value:u[metric] })),
  }));
});

function pendingText(row: HistoryRow | null | undefined): string {
  const r = row?.report;
  if (!r) return "还没有这场比赛的战报。";
  switch (r.state) {
    case "cancelled":
      return "这场比赛在准备阶段取消，不获取战报。";
    case "pending":
      return `正在等数据源收录战报：已经试了 ${r.attempts} 次，${date(r.nextAt)} 再试。`;
    case "gaveUp":
      return `试了 ${r.attempts} 次都没有取到战报${r.lastError ? `（${r.lastError}）` : ""}，不再自动尝试。`;
    default:
      return "还没有这场比赛的战报。";
  }
}
</script>

<template>
  <section class="card report">
    <div class="row head">
      <h2>{{ previewMap ?? view?.map ?? row?.map ?? (view?.analysis?.mapId != null ? `地图 #${view.analysis.mapId}` : "战报") }}</h2>
      <span class="hint num">对局 ID {{ id }}</span>
      <HistoryLogToolbar :match-id="id" :player-preview="perspectiveId != null" :cancelled="row?.report.state === 'cancelled'" />
    </div>
    <p v-if="failure" class="error">{{ failure }}</p>
    <template v-if="view && !view.analysis">
      <p class="hint">{{ view.mode === "unknown" ? "模式未确认" : matchModeNames[view.mode] }} · 已归档。专精识别和战报统计仅适用于多人对战。</p>
    </template>
    <template v-else-if="view?.analysis">
      <div class="row head">
        <span class="hint">{{ matchModeNames[view.mode] }} · {{ view.analysis.teams[0]?.players ?? 0 }} v {{ view.analysis.teams[1]?.players ?? 0 }}<template v-if="view.mode === 'custom'"> · 不计入玩家统计</template></span>
        <MatchTag v-if="view.isDraw" kind="draw" />
        <span v-else-if="result" class="result" :class="result === '胜' ? 'win' : 'loss'">{{ result }}</span>
        <span class="hint">
          {{ date(view.analysis.startTime) }} ·
          时长 {{ view.analysis.durationSecs != null ? mmss(view.analysis.durationSecs * 1000) : "–" }}
        </span>
      </div>
      <p v-if="view.spectators.length" class="hint">旁观者 {{ view.spectators.length }} 人：<template v-for="(p, i) in view.spectators" :key="p.id"><span v-if="i">、</span><a class="name" href="#" @click.prevent="openPlayer(p.id)">{{ p.name ?? `ID ${p.id}` }}</a></template></p>
      <p v-if="view.aiPlayers.some(n => n > 0)" class="hint">AI：Alpha {{ view.aiPlayers[0] }} · Bravo {{ view.aiPlayers[1] }}；下方统计为真人玩家。</p>

      <div class="teams">
        <div v-for="team in teamOrder" :key="team" class="team" :style="{ borderTopColor: teamColor(team) }">
          <template v-for="t in view.analysis.teams.filter((x) => x.team === team)" :key="t.team">
            <div class="row">
              <strong>{{ teamLabel(team) }}</strong>
              <span v-if="t.won != null" :class="t.won ? 'ok' : 'hint'">{{ t.won ? "获胜" : "失败" }}</span>
              <span class="hint">{{ t.players }} 人 · 均分 {{ rating(t.avgRating) }}</span>
              <span class="points num">{{ t.points == null ? "–" : count(t.points) + " 分" }}</span>
            </div>
            <dl class="figures">
              <div><dt>出兵价值</dt><dd class="num">{{ count(t.deployedValue) }} 分</dd></div>
              <div><dt>击毁价值</dt><dd class="num">{{ count(t.destructionScore) }} 分</dd></div>
              <div><dt>损失价值</dt><dd class="num">{{ count(t.lossesScore) }} 分</dd></div>
              <div><dt>击毁 / 损失</dt><dd class="num">{{ count(t.destruction) }} / {{ count(t.losses) }}</dd></div>
              <div><dt>占点</dt><dd class="num">{{ count(t.objectives) }}</dd></div>
              <div><dt>补给消耗</dt><dd class="num">{{ count(t.supplyConsumed) }} kg</dd></div>
            </dl>
            <table v-if="t.players" class="team-stats" :aria-label="`${teamLabel(team)}玩家战绩`">
              <thead>
                <tr>
                  <th scope="col" class="left">{{ view.mode === 'ranked' ? '玩家 / ELO' : '玩家' }}</th>
                  <th scope="col">摧毁分</th>
                  <th scope="col">损失分</th>
                  <th scope="col" title="摧毁分 ÷ 损失分">K/D</th>
                  <th scope="col">占点</th>
                </tr>
              </thead>
              <tbody>
                <template v-for="p in scoreboard.filter(p => p.team === team)" :key="p.id">
                  <tr :class="{ self: p.id === (perspectiveId ?? view.selfId), 'replay-player': destructions }" @click="toggleReplayPlayer(p.id)">
                    <th scope="row" class="left">
                      <div class="score-player">
                        <button v-if="destructions" type="button" class="disclose" :aria-label="`${name(p)}的单位摧毁明细`"
                          :aria-expanded="replayExpanded.has(p.id)" :aria-controls="`${replayPrefix}-${p.id}`" @click.stop="toggleReplayPlayer(p.id)">
                          <span aria-hidden="true">{{ replayExpanded.has(p.id) ? '▾' : '▸' }}</span>
                        </button>
                        <span class="swatch" :style="{background:playerColor(p.id)}" aria-hidden="true" />
                        <a class="name" href="#" :title="name(p)" @click.prevent.stop="openPlayer(p.id)">{{ name(p) }}</a>
                        <span v-if="p.delta" class="num delta" :class="{ up: Number(p.delta) > 0, down: Number(p.delta) < 0 }"
                          :title="`ELO ${rating(p.oldRating)} → ${rating(p.newRating)}`" :aria-label="`ELO 变化 ${p.delta}`">{{ p.delta }}</span>
                      </div>
                    </th>
                    <td class="num">{{ count(p.destructionScore) }}</td>
                    <td class="num">{{ count(p.lossesScore) }}</td>
                    <td class="num">{{ ratio(p.destructionScore != null && p.lossesScore != null && p.lossesScore > 0 ? p.destructionScore / p.lossesScore : null) }}</td>
                    <td class="num">{{ count(p.objectives) }}</td>
                  </tr>
                  <tr v-if="replayExpanded.has(p.id)" :id="`${replayPrefix}-${p.id}`">
                    <td colspan="5"><ReplayUnitList :units="replayPlayers.get(p.id)?.units ?? []" :targets="targets" /></td>
                  </tr>
                </template>
              </tbody>
            </table>
          </template>
        </div>
      </div>
    </template>
    <section v-if="!isCancelled()" class="replay-panel" aria-label="对局回放">
      <div class="row">
        <h3>对局回放</h3>
        <span v-if="destructions" class="hint">{{ destructions.deathCount }} 条摧毁记录</span>
        <span v-else-if="listLoading" class="hint" role="status">正在读取摧毁列表…</span>
        <span v-else-if="listError" class="hint" :title="listError">摧毁列表读取失败 <button @click="loadDestructions">重试</button></span>
        <span v-else class="hint">暂无摧毁列表</span>
        <div class="replay-actions">
          <button type="button" :disabled="!!replayBusy" @click="readReplay('import')">选择本机回放…</button>
          <button type="button" :title="replay?.path" :disabled="!!replayBusy" @click="revealReplay">打开文件位置</button>
          <button type="button" :aria-expanded="auditOpen" @click="toggleAudit">
            {{ auditOpen ? '收起雷达/视野自检' : '雷达与视野自检' }}
          </button>
          <button type="button" class="replay-toggle" :aria-expanded="replayOpen" :aria-controls="`${replayPrefix}-panel`" @click="toggleReplay">
            {{ replayOpen ? '收起回放' : '展开回放' }}
          </button>
        </div>
      </div>
      <p v-if="replayBusy" class="hint" role="status">{{ replayBusy }}</p>
      <p v-else-if="replayError" class="error" role="alert">{{ replayError }}</p>
      <div v-if="auditOpen" class="audit-box">
        <p v-if="auditLoading" class="hint" role="status">正在统计防空雷达开关与视野盲区阵亡…</p>
        <p v-else-if="auditError" class="error" role="alert">{{ auditError }}</p>
        <template v-else-if="audit">
          <div class="audit-kpis num">
            <span>防空雷达平台 <b>{{ audit.radarSummary.platformCount }}</b></span>
            <span>雷达开机占比 <b>{{ audit.hasRadarTelemetry ? `${audit.radarSummary.dutyCyclePct}%` : '无 0xd1 遥测' }}</b></span>
            <span>雷达切换 <b>{{ audit.radarSummary.totalToggles }} 次</b><template v-if="audit.radarSummary.togglesPerMin != null">（{{ audit.radarSummary.togglesPerMin }}/分）</template><template v-else-if="audit.radarSummary.platformCount > 0">（短时样本）</template></span>
            <span :class="{ bad: audit.radarSummary.radarOnDeaths > 0 }">开雷达阵亡 <b>{{ audit.radarSummary.radarOnDeaths }}</b></span>
            <span>盲区阵亡 <b>{{ audit.visionSummary.visionGapDeaths }}/{{ audit.visionSummary.totalFriendlyDeaths }}</b>（{{ audit.visionSummary.visionGapSharePct }}%）</span>
            <span>侦察覆盖 <b>{{ audit.visionSummary.reconUptimePct }}%</b></span>
            <span class="audit-terrain-tag" :class="audit.terrainMode">
              {{ audit.terrainMode === 'heightfield' ? '高程通视（含地形高差，未计树林/建筑遮蔽）' : '平地近似（未计地形高差/树林/建筑遮蔽）' }}
            </span>
          </div>
          <p v-if="!audit.hasRadarTelemetry" class="hint">该回放缺少 0xd1 实时雷达遥测流，雷达开关统计不可用；视野盲区阵亡按未开雷达通视估算。</p>

          <div v-if="audit.worstThreeMinWindow || audit.firstHeavyLoss || audit.efficiencyTimeline.length" class="audit-section">
            <div class="eff-head">
              <strong>30 秒净效率时间线（最亏 3 分钟 &amp; 首次重损定位）</strong>
              <div class="eff-actions">
                <button
                  v-if="audit.worstThreeMinWindow"
                  type="button"
                  class="jump-btn bad"
                  @click="jumpToReplayMoment(audit.worstThreeMinWindow.topLossT, audit.worstThreeMinWindow.topLossUnitId, audit.team)"
                >
                  定位最亏 3 分钟 ({{ mmss(audit.worstThreeMinWindow.startSec * 1000) }}–{{ mmss(audit.worstThreeMinWindow.endSec * 1000) }}, {{ audit.worstThreeMinWindow.netValue }}分)
                </button>
                <button
                  v-if="audit.firstHeavyLoss"
                  type="button"
                  class="jump-btn"
                  @click="jumpToReplayMoment(audit.firstHeavyLoss.t, audit.firstHeavyLoss.unitId, audit.team)"
                >
                  定位首次重损 ({{ mmss(audit.firstHeavyLoss.t * 1000) }} · {{ audit.firstHeavyLoss.unitName }} {{ audit.firstHeavyLoss.cost }}分)
                </button>
              </div>
            </div>
            <div v-if="audit.efficiencyTimeline.length" class="eff-bars" role="list" aria-label="30秒净效率时间线">
              <button
                v-for="b in audit.efficiencyTimeline"
                :key="b.startSec"
                type="button"
                class="eff-bar-cell"
                :class="{
                  pos: b.netValue > 0,
                  neg: b.netValue < 0,
                  worst: audit.worstThreeMinWindow && b.startSec >= audit.worstThreeMinWindow.startSec && b.endSec <= audit.worstThreeMinWindow.endSec,
                }"
                :title="`${mmss(b.startSec * 1000)}–${mmss(b.endSec * 1000)}｜击毁 +${b.killValue} 分 (${b.killCount}) · 损失 -${b.lossValue} 分 (${b.lossCount}) · 净差 ${b.netValue >= 0 ? '+' : ''}${b.netValue} 分（点击跳转回放）`"
                @click="jumpToReplayMoment(b.startSec, null, audit.team)"
              >
                <span
                  class="eff-fill"
                  :style="{
                    height: `${Math.min(100, Math.max(8, Math.round((Math.abs(b.netValue) / Math.max(200, ...audit.efficiencyTimeline.map(x => Math.abs(x.netValue)))) * 100)))}%`,
                  }"
                />
              </button>
            </div>
            <p v-if="audit.worstThreeMinWindow" class="hint num">
              最亏窗口 {{ mmss(audit.worstThreeMinWindow.startSec * 1000) }}–{{ mmss(audit.worstThreeMinWindow.endSec * 1000) }}：击毁 +{{ audit.worstThreeMinWindow.killValue }} / 损失 -{{ audit.worstThreeMinWindow.lossValue }}（净 {{ audit.worstThreeMinWindow.netValue }} 分）<template v-if="audit.worstThreeMinWindow.topLossUnitName">，最大单损：<b>{{ audit.worstThreeMinWindow.topLossUnitName }}</b>（{{ audit.worstThreeMinWindow.topLossCost }} 分）</template>。
            </p>
            <p v-if="audit.firstHeavyLoss" class="hint num">
              首次重损（≥200 分）：{{ mmss(audit.firstHeavyLoss.t * 1000) }} <b>{{ audit.firstHeavyLoss.unitName }}</b>（{{ audit.firstHeavyLoss.cost }} 分）被 {{ audit.firstHeavyLoss.killerName }} 击毁。
            </p>
          </div>

          <div v-if="audit.radarOnDeathEvents.length" class="audit-section">
            <strong>开雷达状态阵亡（防 SEAD / 反炮自检）</strong>
            <ul class="audit-list">
              <li v-for="ev in audit.radarOnDeathEvents" :key="`rd-${ev.unitId}-${ev.t}`">
                <span class="num">{{ mmss(ev.t * 1000) }}</span>
                <b>{{ ev.unitName }}</b>
                <span class="hint">被 {{ ev.killerName }} 击毁（死前已持续开雷达 {{ ev.radarOnStreakSecs }}s）</span>
                <button type="button" class="jump-btn" @click="jumpToReplayMoment(ev.t, ev.unitId, audit.team)">回放定位</button>
              </li>
            </ul>
          </div>
          <div v-if="audit.visionGapEvents.length" class="audit-section">
            <strong>视野盲区阵亡（被未点亮敌方击毁，共 {{ audit.visionGapEvents.length }} 次）</strong>
            <ul class="audit-list">
              <li v-for="ev in audit.visionGapEvents.slice(0, 15)" :key="`vg-${ev.unitId}-${ev.t}`">
                <span class="num">{{ mmss(ev.t * 1000) }}</span>
                <b>{{ ev.unitName }}</b>
                <span class="hint">被未点亮的 {{ ev.killerName }} 击毁<template v-if="ev.distanceM != null">（距 {{ ev.distanceM }}m）</template></span>
                <button type="button" class="jump-btn" @click="jumpToReplayMoment(ev.t, ev.unitId, audit.team)">回放定位</button>
              </li>
            </ul>
          </div>
          <p v-if="!audit.radarOnDeathEvents.length && !audit.visionGapEvents.length" class="hint">未检出开雷达阵亡或视野盲区阵亡记录。</p>
        </template>
      </div>
      <div ref="replayAnchor" :id="`${replayPrefix}-panel`" :hidden="!replayOpen">
        <button v-if="!replay" type="button" :disabled="!!replayBusy" @click="readReplay('download')">下载本场回放</button>
        <p v-if="!replayBusy && !replayError && !replay" class="hint">本机未找到本场回放，单位回收时间可能不准确。</p>
        <MatchReplayView v-if="replayOpen && replay" ref="replayViewRef" :key="replay.path" :match-id="replay.matchId" :palette="replayPalette"
          :observer="perspectiveId ?? localId" :initial-scene="replaySceneCache" @roster="replayRoster = $event" @scene-loaded="onReplaySceneLoaded" />
      </div>
      <details v-for="p in extraReplayPlayers" :key="p.id ?? 'unknown'" class="replay-extra">
        <summary>{{ replayPlayerName(p) }} · 单位摧毁明细</summary>
        <ReplayUnitList :units="p.units" :targets="targets" />
      </details>
    </section>

    <template v-if="view?.analysis">
      <h3>累计净出兵与损失价值</h3>
      <p class="hint">实线为净出兵价值，虚线为阵亡单位的累计价值，均按原出兵者归队。</p>
      <div class="curve-switches" role="group" aria-label="价值曲线">
        <button v-for="key in curveKeys" :key="key.name" type="button" :aria-pressed="!hiddenCurves.includes(key.name)" @click="toggleCurve(key.name)">
          <i aria-hidden="true" :class="{ dashed:key.loss }" :style="{borderColor:teamColor(key.team)}" />{{ key.name }}
        </button>
      </div>
      <EChart v-if="curveOption" :option="curveOption" :height="220" label="双方累计净出兵价值（实线）与损失价值（虚线）" />

      <SortieExplorer :key="view.analysis.matchId" :analysis="view.analysis" :players="players" :teams="teamOrder" :player-color="playerColor" :custom-colors="customEnabled"
        :team-label="teamLabel" :team-color="teamColor" :loading-scores="listLoading" @range="(start, end) => selectedRange = [start, end]" />
      <PlayerClassBars :rows="compositionRows" :teams="teamOrder" :team-color="teamColor" :player-color="playerColor"
        :metric="compositionMetrics[compositionMetric].name" label="兵种构成">
        <template #controls>
          <h3>兵种构成</h3>
          <label>统计 <select v-model="compositionMetric" class="composition-metric">
            <option v-for="metric in compositionOptions" :key="metric.value" :value="metric.value">{{ metric.label }}</option>
          </select></label>
        </template>
        <template #hint>全场统计。{{ compositionMetrics[compositionMetric].hint }}<template v-if="compositionMetric === 'destructionScore'">已核对 {{ compositionRows.length }} / {{ players.length }} 名玩家的单位明细。</template><template v-else-if="compositionMetric === 'value' || compositionMetric === 'lossValue'">{{ priceHint }}</template></template>
      </PlayerClassBars>
      <SupplyAnalysis :key="'supply-'+view.analysis.matchId" :players="view.supply" :teams="teamOrder" :team-label="teamLabel" :team-color="teamColor" :player-color="playerColor" />

      <h3>玩家</h3>
      <div class="table-scroll"><table>
        <thead>
          <tr>
            <th class="left">玩家</th>
            <th>ELO</th>
            <th>出兵价值</th>
            <th>击毁价值</th>
            <th>损失价值</th>
            <th>击毁 / 损失</th>
            <th>占点</th>
            <th>补给消耗</th>
            <th>出兵次数</th>
            <th>阵亡</th>
            <th>最后出兵</th>
          </tr>
        </thead>
        <tbody>
          <template v-for="p in players" :key="p.id">
            <tr class="player" tabindex="0" :aria-expanded="expanded === p.id" :aria-controls="`player-units-${p.id}`" :class="{ self: p.id === (perspectiveId ?? view.selfId), open: expanded === p.id }" @click="expanded = expanded === p.id ? null : p.id" @keydown.enter.self="expanded = expanded === p.id ? null : p.id" @keydown.space.self.prevent="expanded = expanded === p.id ? null : p.id">
              <td class="left">
                <span class="swatch" :style="{ background: playerColor(p.id) }" />
                <a href="#" class="name" title="打开玩家档案" @click.prevent.stop="openPlayer(p.id)">{{ name(p) }}</a>
                <UnitPreferenceBadge :preference="preferences[p.id]" />
                <PlayerRatingBadge :rating="playerRatings[p.id]" />
                <span v-if="p.deserter" class="flag" title="游戏记录的离场">离场</span>
              </td>
              <td class="num">
                {{ rating(p.oldRating) }}<span v-if="eloDelta(p)" class="delta" :class="{ up:Number(eloDelta(p)) > 0, down:Number(eloDelta(p)) < 0 }"> {{ eloDelta(p) }}</span>
              </td>
              <td class="num strong">{{ count(p.deployedValue) }}</td>
              <td class="num">{{ count(p.destructionScore) }}</td>
              <td class="num">{{ count(p.lossesScore) }}</td>
              <td class="num">{{ count(p.destruction) }} / {{ count(p.losses) }}</td>
              <td class="num">{{ count(p.objectives) }}</td>
              <td class="num">{{ count(p.supplyConsumed) }}<template v-if="p.supplyConsumed != null"> kg</template></td>
              <td class="num">{{ p.sorties }}<span v-if="p.refunded" class="hint">（回收 {{ p.refunded }}）</span></td>
              <td class="num">{{ p.dead }}</td>
              <td class="num">{{ p.lastSpawnSecs != null ? mmss(p.lastSpawnSecs * 1000) : "–" }}</td>
            </tr>
            <tr v-if="expanded === p.id" :id="`player-units-${p.id}`" class="units-row">
              <td colspan="11">
                <table class="units">
                  <thead>
                    <tr>
                      <th class="left">单位</th>
                      <th class="left">兵种</th>
                      <th>次数</th>
                      <th>回收</th>
                      <th>阵亡</th>
                      <th>击毁</th>
                      <th>伤害</th>
                      <th>净投入价值</th>
                      <th>首次出兵</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr v-for="u in p.units" :key="u.variantKey">
                      <td class="left">{{ u.unitName }}</td>
                      <td class="left hint">{{ unitClassNames[u.class] }}</td>
                      <td class="num">{{ u.count }}</td>
                      <td class="num">{{ u.refunded || "" }}</td>
                      <td class="num">{{ u.dead }}</td>
                      <td class="num">{{ u.kills }}</td>
                      <td class="num">{{ count(u.damage) }}</td>
                      <td class="num">{{ count(u.value) }}</td>
                      <td class="num">{{ u.firstSpawnSecs != null ? mmss(u.firstSpawnSecs * 1000) : "–" }}</td>
                    </tr>
                  </tbody>
                </table>
                <p v-if="p.transferredOut" class="hint">其中 {{ p.transferredOut }} 个单位转交给了队友。</p>
              </td>
            </tr>
          </template>
        </tbody>
      </table></div>

      <p class="hint foot">
        队伍与玩家的合计使用本场战报的原始统计。{{ priceHint }}点玩家一行展开他的单位明细。
      </p>
      <p v-if="!view.analysis.catalogComplete" class="error">
        {{ view.catalogFetchedAt == null ? "还没有单位目录，" : "有单位不在单位目录里，" }}单位名称和估算价值可能不全。
      </p>
    </template>
    <template v-else-if="!view && !loading">
      <p class="hint">{{ pendingText(row) }}</p>
      <button v-if="row?.report.state !== 'cancelled'" class="primary" :disabled="requesting" @click="requestNow">{{ requesting ? "正在请求…" : "立即获取战报" }}</button>
    </template>
    <p v-else-if="!view" class="hint">正在读取…</p>
  </section>
</template>

<style scoped>
.replay-panel { margin-top: 16px; padding: 12px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); }
.replay-panel h3, .replay-panel p { margin: 0; }
.replay-panel p, .replay-extra { margin-top: 6px; }
.replay-panel > .row { flex-wrap: wrap; }
.replay-actions { display: flex; flex-wrap: wrap; gap: 6px; margin-inline-start: auto; }
.audit-box {
  margin-top: 8px;
  padding: 10px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 8px;
  font-size: calc(12px * var(--bax-font-scale));
}
.audit-kpis { display: flex; flex-wrap: wrap; gap: 6px 14px; color: var(--bax-soft); }
.audit-kpis b { color: var(--bax-fg); }
.audit-kpis .bad b { color: var(--bax-bad); }
.audit-terrain-tag {
  padding: 0 6px;
  border-radius: 3px;
  font-size: calc(11px * var(--bax-font-scale));
  background: var(--bax-surface);
  color: var(--bax-muted);
}
.audit-terrain-tag.flat_approx {
  background: color-mix(in srgb, var(--bax-warn) 16%, transparent);
  color: var(--bax-warn);
}
.audit-section { display: grid; gap: 4px; }
.audit-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 4px;
  max-height: 190px;
  overflow-y: auto;
}
.audit-list li {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 8px;
  padding: 4px 6px;
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface);
}
.jump-btn {
  margin-inline-start: auto;
  padding: 2px 8px;
  font-size: calc(11px * var(--bax-font-scale));
}
.replay-player, .replay-extra summary { cursor: pointer; }
.team-stats .disclose { flex: none; padding: 0; min-width: 24px; min-height: 24px; border: 0; background: transparent; color: var(--bax-accent-text); }
.replay-player:hover { background: var(--bax-surface); }
.curve-switches {display:flex;flex-wrap:wrap;gap:4px 10px;}
.curve-switches button {display:inline-flex;align-items:center;gap:6px;background:transparent;color:var(--bax-fg);padding:4px;border:0;}
.curve-switches button[aria-pressed="false"] {color:var(--bax-muted);text-decoration:line-through;}
.curve-switches i {width:30px;border-top:2px solid;}
.curve-switches i.dashed {border-top-style:dashed;}
.curve-switches button[aria-pressed="false"] i {opacity:.4;}
.composition-metric { background:var(--bax-surface-2); color:var(--bax-fg); border:1px solid var(--bax-faint); border-radius:var(--bax-radius-xs); padding:4px; }
.report h3 { color: var(--bax-fg); font-size: calc(14px * var(--bax-font-scale)); }
.report {
  min-width: 0;
}
.table-scroll { overflow-x: auto; scrollbar-color: var(--bax-faint) var(--bax-surface); }
@media (max-width: 650px) {
  .report { padding: 12px; }
  .teams { grid-template-columns: 1fr !important; }
}

.head h2 {
  margin: 0;
}

.result {
  padding: 1px 10px;
  border-radius: var(--bax-radius-xs);
  font-weight: 600;
  font-size: calc(13px * var(--bax-font-scale));
}

.result.win {
  background: color-mix(in srgb, var(--bax-good) 15%, transparent);
  color: var(--bax-good);
}

.result.loss {
  background: color-mix(in srgb, var(--bax-bad) 15%, transparent);
  color: var(--bax-bad);
}

.teams {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, calc(320px * var(--bax-font-scale))), 1fr));
  gap: calc(12px * var(--bax-density));
  margin-top: calc(16px * var(--bax-density));
}

.team {
  padding: calc(10px * var(--bax-density)) calc(12px * var(--bax-density));
  border: 1px solid var(--bax-border);
  border-top: 2px solid;
  border-radius: var(--bax-radius-sm);
  background: var(--bax-surface-2);
}

.points {
  margin-left: auto;
  font-size: calc(18px * var(--bax-font-scale));
  font-weight: 600;
  color: var(--bax-value);
}

.figures {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 6px 12px;
  margin: 8px 0 0;
}

.figures dt {
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-muted);
}

.figures dd {
  margin: 0;
  font-weight: 600;
}

.team-stats {
  margin-top: calc(12px * var(--bax-density));
  border-top: 1px solid var(--bax-border);
  table-layout: fixed;
}

.team-stats thead th:first-child {
  width: 42%;
}

.team-stats :is(th, td) {
  padding-inline: 0 0.6em;
}

.team-stats :is(th, td):last-child {
  padding-right: 0;
}

.team-stats tbody th {
  color: var(--bax-fg);
  font: inherit;
}

.score-player { display:flex; align-items:center; gap:4px; min-width:0; }
.score-player .delta { flex:none; font-weight:600; }

.team-stats .name {
  min-width:0;
  overflow: hidden;
  text-overflow: ellipsis;
}

.team-stats tbody tr:last-child > * {
  border-bottom: 0;
}

table {
  width: 100%;
  border-collapse: collapse;
  font-size: calc(13px * var(--bax-font-scale));
}

th,
td {
  padding: calc(4px * var(--bax-density)) 8px;
  text-align: right;
  white-space: nowrap;
  border-bottom: 1px solid var(--bax-border);
}

th {
  font-weight: 500;
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-muted);
}

.left {
  text-align: left;
}

tr.player {
  cursor: pointer;
}

tr.player.open {
  background: var(--bax-surface-2);
}
tr.player:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: -2px; }

tr.self .name {
  font-weight: 600;
}

.swatch {
  display: inline-block;
  width: 3px;
  height: 12px;
  margin-right: 6px;
  vertical-align: -1px;
  border-radius: 1px;
}

.name {
  color: inherit;
  text-decoration: none;
}

.name:hover {
  color: var(--bax-accent-text);
  text-decoration: underline;
}

.flag {
  margin-left: 6px;
  padding: 0 5px;
  border-radius: min(3px, var(--bax-radius-xs));
  font-size: calc(11px * var(--bax-font-scale));
  background: var(--bax-surface-2);
  color: var(--bax-muted);
  border: 1px solid var(--bax-border);
}

.strong {
  font-weight: 600;
}

.delta {
  font-size: calc(12px * var(--bax-font-scale));
}

.delta.up {
  color: var(--bax-good);
}

.delta.down {
  color: var(--bax-bad);
}

.units-row > td {
  padding: 6px 8px 12px 24px;
  background: var(--bax-surface-2);
}

.units th,
.units td {
  border-bottom-color: var(--bax-divider);
}

.foot {
  margin-top: calc(16px * var(--bax-density));
}
.eff-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 10px;
}
.eff-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.jump-btn.bad {
  border-color: var(--bax-bad);
  color: var(--bax-bad);
}
.eff-bars {
  display: flex;
  align-items: flex-end;
  gap: 2px;
  height: 44px;
  padding: 4px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface);
  overflow-x: auto;
}
.eff-bar-cell {
  flex: 1 0 6px;
  max-width: 14px;
  height: 100%;
  padding: 0;
  border: none;
  border-radius: 2px;
  background: transparent;
  display: flex;
  align-items: flex-end;
  cursor: pointer;
}
.eff-bar-cell.worst {
  background: color-mix(in srgb, var(--bax-bad) 18%, transparent);
  outline: 1px solid color-mix(in srgb, var(--bax-bad) 55%, transparent);
}
.eff-fill {
  display: block;
  width: 100%;
  border-radius: 1px;
  background: var(--bax-faint);
}
.eff-bar-cell.pos .eff-fill { background: var(--bax-good); }
.eff-bar-cell.neg .eff-fill { background: var(--bax-bad); }
</style>
