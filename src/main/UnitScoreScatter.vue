<script setup lang="ts">
import { computed, ref } from "vue";
import { number as chartNumber, type EChartsCoreOption } from "echarts/core";
import type { Team } from "../shared/bindings/Team";
import type { PlayerReport } from "../shared/bindings/PlayerReport";
import EChart from "./EChart.vue";
import HoverTip from "../shared/HoverTip.vue";
import { axisCommon, colors, escapeChartText, tooltipCommon } from "./report-chart";
import { returnLine, scoreLogTicks, type ScorePoint, type unitScatter } from "./unit-scatter";

const props = defineProps<{
  data: ReturnType<typeof unitScatter>; loading: boolean;
  teamLabel: (team: Team) => string; teamColor: (team: Team | null) => string;
  selectedPlayers: Pick<PlayerReport, "id" | "name" | "team">[] | null;
  playerColor: (id: number) => string;
}>();
const showZero = defineModel<boolean>("showZero", { required: true });
const expanded = ref(false);
const logarithmic = ref(false);
const chart = ref<InstanceType<typeof EChart> | null>(null);
const number = new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 1 });
const coefficient = new Intl.NumberFormat("zh-CN", { maximumSignificantDigits: 5 });
const percent = new Intl.NumberFormat("zh-CN", { style: "percent", maximumFractionDigits: 1 });
const rateTip = computed(() => {
  const { returnRate, totalScore, totalCost } = props.data;
  if (returnRate == null) return "所选单位的总价值为 0，无法计算平均回报率。";
  return `原始分值斜率 k = ${coefficient.format(returnRate)}\n总摧毁 ${number.format(totalScore)} 分 ÷ 总价值 ${number.format(totalCost)} 分\n每投入 100 分，平均摧毁 ${number.format(100 * returnRate)} 分。`;
});
const label = (team: ScorePoint["team"]) => team === "mixed" ? "多队重合" : team ? props.teamLabel(team) : "队伍未知";
const color = (team: ScorePoint["team"]) => team === "mixed" ? colors.value.fg : props.teamColor(team);
const symbol = (team: ScorePoint["team"]) => team === "mixed" ? "diamond" : team === "bravo" ? "rect" : "circle";
const legend = computed(() => {
  if (props.selectedPlayers) {
    const present = new Set<number>();
    for (const point of props.data.points) for (const u of point.units.values()) present.add(u.playerId);
    return props.selectedPlayers.filter(p => present.has(p.id)).map(p => ({
      key: String(p.id), label: p.name ?? `ID ${p.id}`, color: props.playerColor(p.id), symbol: symbol(p.team),
    }));
  }
  const present = new Set(props.data.points.map(p => p.team));
  return (["alpha", "bravo", "spectators", null, "mixed"] as const).filter(t => present.has(t)).map(t => ({
    key: String(t), label: label(t), color: color(t), symbol: symbol(t),
  }));
});
function pointColor(point: ScorePoint) {
  if (!props.selectedPlayers) return color(point.team);
  const counts = new Map<number, number>();
  for (const u of point.units.values()) counts.set(u.playerId, (counts.get(u.playerId) ?? 0) + u.count);
  if (counts.size === 1) return props.playerColor(counts.keys().next().value!);
  // Hard stops keep every player's color visible at identical coordinates without moving points.
  let n = 0;
  const colorStops = [...counts].sort(([a], [b]) => a - b).flatMap(([id, count]) => {
    const start = n / point.count, color = props.playerColor(id);
    n += count;
    return [{ offset: start, color }, { offset: n / point.count, color }];
  });
  return { type: "linear", x: 0, y: 0, x2: 1, y2: 0, colorStops };
}
const option = computed<EChartsCoreOption>(() => {
  const c = colors.value;
  const log = logarithmic.value;
  // Inside zoom operates in linear percentages. Project both axes first so their zoom anchors follow the cursor.
  const project = (v: number) => log ? Math.log10(1 + v) : v;
  const maxCost = props.data.points.reduce((max, p) => Math.max(max, p.cost), 0);
  const maxScore = props.data.points[0]?.score ?? 0;
  function axis(max: number) {
    const base = { ...axisCommon.value, axisLine: { show: true, lineStyle: { color: c.faint } } };
    if (!log) {
      // Use the same upper bound for the first render and the percentage-based zoom window.
      const step = Math.max(1, chartNumber.nice(Math.max(1, max) / 5, true));
      return { ...base, type: "value", min: 0, max: Math.max(1, Math.ceil(max / step) * step), minInterval: 1, splitNumber: 5 };
    }
    const ticks = scoreLogTicks(max);
    return { ...base, type: "value", min: 0, max: project(ticks[ticks.length - 1]), splitNumber: 6,
      axisLabel: { ...base.axisLabel, hideOverlap: true, formatter: (v: number) => number.format(10 ** v - 1) } };
  }
  const rate = props.data.returnRate;
  // End the reference at the observed price or score boundary, whichever is reached first.
  const end = rate != null && rate > 0 ? Math.min(maxCost, maxScore / rate) : maxCost;
  const zoom = { type: "inside", filterMode: "none", zoomOnMouseWheel: true, moveOnMouseMove: true,
    moveOnMouseWheel: false, minSpan: 1, cursorGrab: "grab", cursorGrabbing: "grabbing" };
  return {
    animation: false,
    dataZoom: [{ ...zoom, xAxisIndex: 0 }, { ...zoom, yAxisIndex: 0 }],
    grid: { left: 12, right: 22, top: 26, bottom: 46, containLabel: true },
    xAxis: { ...axis(maxCost), name: "单位价值（分）", nameLocation: "middle", nameGap: 28,
      nameTextStyle: { color: c.muted } },
    yAxis: axis(maxScore),
    tooltip: { ...tooltipCommon.value, trigger: "item", formatter: ({seriesId, dataIndex}: {seriesId:string; dataIndex:number}) => {
      if (seriesId === "average-return") return "平均回报率<br>" + rateTip.value.replaceAll("\n", "<br>");
      const point = props.data.points[dataIndex];
      if (!point) return "";
      const list = [...point.units.values()].slice(0, 8).map(u =>
        escapeChartText(u.name) + " · " + escapeChartText(u.player) + (u.count > 1 ? " ×" + u.count : ""));
      if (point.units.size > list.length) list.push("其余见图下的单位明细");
      return ["价值 " + number.format(point.cost) + " 分　摧毁 " + number.format(point.score) + " 分",
        label(point.team) + " · " + point.count + " 次出兵", ...list].join("<br>");
    }},
    series: [{ id: "average-return", name: "平均回报率", type: "lines", coordinateSystem: "cartesian2d", polyline: true,
      lineStyle: { color: c.fg, type: "dashed", width: 2, opacity: 0.85 }, emphasis: { lineStyle: { width: 3, opacity: 1 } },
      data: rate == null ? [] : [{ coords: returnLine(rate, end, log) }] },
    { type: "scatter", z: 3, clip: true, data: props.data.points.map(p => ({
      value: [project(p.cost), project(p.score)], symbol: symbol(p.team), symbolSize: Math.min(22, 8 + Math.log2(p.count) * 2.6),
      itemStyle: { color: pointColor(p), opacity: 0.78, borderColor: c.surface, borderWidth: 1 },
    })) }],
  };
});
</script>
<template>
  <section class="scatter" aria-label="单位价值与摧毁分散点图">
    <header>
      <h4>单位价值与摧毁分</h4>
      <div class="chart-controls"><label class="zero"><input v-model="showZero" type="checkbox" />显示零摧毁单位</label>
      <div class="scale" role="group" aria-label="散点图坐标轴">
        <button type="button" :aria-pressed="!logarithmic" @click="logarithmic = false">线性轴</button>
        <button type="button" :aria-pressed="logarithmic" @click="logarithmic = true">对数轴</button>
      </div></div>
    </header>
    <p v-if="data.plotted || data.excludedZero" class="coverage">{{ data.plotted }} 次出兵<span v-if="data.average != null"> · 单次平均摧毁 {{ number.format(data.average) }} 分</span><span v-if="data.excludedZero"> · 已排除 {{ data.excludedZero }} 次零摧毁</span><span v-if="data.missing"> · {{ data.missing }} 次缺少可核对的价格或摧毁明细</span><template v-if="data.plotted"> · 点越大，重合次数越多。<span v-if="selectedPlayers && selectedPlayers.length > 1">重合点按玩家出兵次数分色。</span><span v-if="logarithmic">双轴按 log₁₀(1 + 分值) 显示。</span></template></p>
    <template v-if="data.plotted">
      <div class="plot-head"><span>摧毁分数（分）</span><span class="keys"><span v-for="entry in legend" :key="entry.key"><i :class="entry.symbol" :style="{background:entry.color}" />{{ entry.label }}</span>
        <HoverTip v-slot="{trigger}" :items="[{key:'rate', title:'平均回报率', detail:rateTip}]">
          <span v-bind="trigger('rate')" class="mean"><i v-if="data.returnRate != null" />平均回报率 {{ data.returnRate == null ? '–' : percent.format(data.returnRate) }}</span>
        </HoverTip>
      </span></div>
      <EChart ref="chart" :option="option" :height="320" @dblclick="chart?.resetZoom()"
        :label="`单位价值与摧毁分，${logarithmic ? '对数轴' : '线性轴'}。\n${rateTip} 单位明细见下表。`" />
      <p class="gesture-hint">滚轮缩放，放大后按住左键拖动，双击还原视图。</p>
      <details @toggle="expanded = ($event.target as HTMLDetailsElement).open"><summary>单位明细</summary>
        <div v-if="expanded" class="table-wrap"><table>
          <thead><tr><th>单位</th><th>出兵玩家</th><th>单位价值</th><th>摧毁分</th><th>次数</th></tr></thead>
          <tbody v-for="p in data.points" :key="p.cost+'/'+p.score"><tr v-for="[key, u] in p.units" :key="key">
            <td>{{ u.name }}</td><td><i v-if="selectedPlayers" class="player-chip" :style="{background:playerColor(u.playerId)}" />{{ u.player }}</td><td>{{ p.cost }}</td><td>{{ p.score }}</td><td>{{ u.count }}</td>
          </tr></tbody>
        </table></div>
      </details>
    </template>
    <p v-else class="empty" role="status">{{ !data.eligible ? "没有符合筛选的单位。" : data.excludedZero === data.eligible ? "这些单位的摧毁分均为 0。勾选「显示零摧毁单位」可查看。" : loading ? "正在读取战报摧毁明细…" : "缺少可核对的单位价值或战报摧毁明细。" }}</p>
  </section>
</template>
<style scoped>
.scatter { margin:16px 0; font-variant-numeric:tabular-nums; }
header,.plot-head,.keys,.keys span,.mean { display:flex; align-items:center; gap:8px; }
header,.plot-head { justify-content:space-between; flex-wrap:wrap; }
h4 { margin:0; color:var(--bax-fg); }
.coverage,.keys,.mean,.plot-head,.empty { color:var(--bax-soft); font-size:calc(12px * var(--bax-font-scale)); }
.coverage { margin:6px 0 18px; }
.gesture-hint { color:var(--bax-muted); font-size:calc(12px * var(--bax-font-scale)); margin:0 0 8px; }
.scale { display:inline-flex; gap:2px; }
.chart-controls,.zero { display:flex; align-items:center; gap:10px; }.zero { gap:4px;cursor:pointer; }
.player-chip { display:inline-block;width:8px;height:8px;margin-right:5px; }
.scale button { padding:3px 9px; font-size:calc(12px * var(--bax-font-scale)); }
.scale button[aria-pressed=true] { border-color:var(--bax-accent); color:var(--bax-fg); background:var(--bax-selected-bg); }
.keys .mean { color:var(--bax-fg); cursor:help; }.keys .mean i { width:19px; height:0; border-top:2px dashed var(--bax-fg); }
.keys { flex-wrap:wrap; gap:12px; }.keys span { gap:5px; }.keys i { width:8px;height:8px; }.circle { border-radius:50%; }.diamond { transform:rotate(45deg); }
.empty { padding:32px 8px; text-align:center; }
summary { cursor:pointer;color:var(--bax-soft); }.table-wrap { max-height:320px;overflow:auto; }
table { border-collapse:collapse; width:100%; }
td,th { padding:5px 8px; text-align:right; border-bottom:1px solid var(--bax-border); }
td:nth-child(-n+2),th:nth-child(-n+2) { text-align:left; }
</style>
