<script lang="ts">
import type { Team } from "../shared/bindings/Team";
import type { UnitClass } from "../shared/bindings/UnitClass";

export interface ClassBarRow {
  id: number;
  name: string;
  team: Team | null;
  models: { id: number | null; name: string; kind: UnitClass; value: number; unitPrice?: number }[];
  note?: string;
}
</script>

<script setup lang="ts">
import { computed, ref } from "vue";
import type { EChartsCoreOption } from "echarts/core";
import { compositionGroups } from "../shared/format";
import { colors, axisCommon, tooltipCommon, escapeChartText } from "./report-chart";
import EChart from "./EChart.vue";

const props = defineProps<{
  rows: ClassBarRow[]; teams: Team[]; teamLabel?: (team: Team) => string;
  teamColor: (team: Team | null) => string; playerColor: (id: number) => string; unit?: string; metric: string; label: string;
}>();
const typeKeys = compositionGroups.map(group => group.key);
const visible = ref(new Set(typeKeys));
const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
const number = new Intl.NumberFormat("zh-CN", { maximumFractionDigits: 2 });
function valueText(value: number) {
  return number.format(value) + (props.unit ? " " + props.unit : "");
}
function toggle(key: UnitClass) {
  if (visible.value.has(key)) visible.value.delete(key);
  else visible.value.add(key);
}
function isolate(key: string) {
  const kind = typeKeys.find(type => type === key);
  if (kind) visible.value = new Set([kind]);
}

// Derive each segment and its tooltip from the same model records.
function summarize(row: ClassBarRow) {
  const segments = new Map(compositionGroups.map(group => {
    const models = new Map<string, { name: string; value: number; unitPrice?: number; count: number }>();
    let value = 0;
    for (const model of row.models) {
      if (!group.classes.includes(model.kind)) continue;
      const key = JSON.stringify([model.id, model.name, model.unitPrice]);
      const entry = models.get(key);
      if (entry) { entry.value += model.value; entry.count++; }
      else models.set(key, { name:model.name, value:model.value, unitPrice:model.unitPrice, count:1 });
      value += model.value;
    }
    return [group.key, { value, details:[...models.values()].sort((a, b) => b.value - a.value) }] as const;
  }));
  return { ...row, segments, total:[...segments.values()].reduce((n, s) => n + s.value, 0) };
}
const bars = computed(() => props.rows.map(summarize));
type Bar = ReturnType<typeof summarize>;

function visibleTotal(row: Bar) {
  let total = 0;
  for (const key of visible.value) total += row.segments.get(key)?.value ?? 0;
  return total;
}
const maximum = computed(() => Math.max(0, ...bars.value.map(visibleTotal)));

function options(rows: Bar[]): EChartsCoreOption {
  const c = colors.value;
  const categories = {
    type:"category", inverse:true, data:rows.map(p => String(p.id)), ...axisCommon.value,
    splitLine:{ show:false },
  };
  const playerAxis = {
    ...categories,
    axisLabel:{
      color:c.fg, fontSize:11 * c.fontScale,
      formatter: (_value: string, i: number) => {
        const row = rows[i];
        const short = row.name.length > 14 ? row.name.slice(0, 13) + "…" : row.name;
        return "{p" + row.id + "|▍}" + short;
      },
      rich:Object.fromEntries(rows.map(p => ["p" + p.id, { color:props.playerColor(p.id), padding:[0, 4, 0, 0] }])),
    },
  };
  const totalsAxis = {
    ...categories, position:"right", axisLine:{ show:false },
    axisLabel:{ ...axisCommon.value.axisLabel, formatter: (_value: string, i: number) => valueText(visibleTotal(rows[i])) },
  };
  return {
    animation:!reduceMotion.matches, animationDuration:240, animationDurationUpdate:240, animationEasingUpdate:"cubicOut",
    grid:{ left:130, right:props.teamLabel ? Math.max(60, valueText(maximum.value).length * 8 * c.fontScale + 14) : 24, top:12, bottom:28 },
    tooltip:{
      ...tooltipCommon.value, trigger:"item", enterable:true,
      formatter:(item: { dataIndex:number; seriesId:UnitClass; seriesName:string; value:number }) => {
        const row = rows[item.dataIndex];
        const segment = row?.segments.get(item.seriesId);
        if (!segment) return "";
        const percent = row.total ? Math.round(item.value / row.total * 100) : 0;
        const player = escapeChartText(row.name);
        const kind = escapeChartText(item.seriesName);
        if (segment.details[0]?.unitPrice != null) {
          const rows = segment.details.map(model => `<tr>
            <td>${escapeChartText(model.name)}</td>
            <td>${number.format(model.unitPrice ?? model.value)}</td><td>x${model.count}</td>
          </tr>`).join("");
          return `<div class="field-tip">
            <div class="field-tip-heading"><strong>${player}</strong><span>${kind}</span></div>
            <div class="field-tip-summary"><span>${escapeChartText(props.metric)}</span>
              <span><b>${valueText(item.value)}</b> · ${percent}%</span></div>
            <div class="field-tip-list"><table><tbody>${rows}</tbody></table></div>
          </div>`;
        }
        const detail = segment.details.map(model =>
          "<div>" + escapeChartText(model.name) + "　" + valueText(model.value) + "</div>").join("");
        return player + " · " + kind + "<br>"
          + props.metric + "　" + valueText(item.value) + "（" + percent + "%）"
          + '<div style="max-height:36vh;overflow:auto;margin-top:6px">' + detail + "</div>";
      },
    },
    xAxis:{ type:"value", ...axisCommon.value, max:props.teamLabel ? maximum.value || 1 : undefined },
    yAxis:props.teamLabel ? [playerAxis, totalsAxis] : [playerAxis],
    series:compositionGroups.map(group => ({
      id:group.key, name:group.name, type:"bar", stack:"value", stackOrder:"seriesAsc",
      color:group.color, barWidth:14, itemStyle:{ borderColor:c.surface, borderWidth:1 }, emphasis:{ focus:"series" },
      data:rows.map(row => visible.value.has(group.key) ? row.segments.get(group.key)?.value ?? 0 : 0),
    })),
  };
}

const panels = computed(() => {
  const labelTeam = props.teamLabel;
  if (!labelTeam) return [{ key:"all", heading:"", rows:bars.value, option:options(bars.value), team:null }];
  const teams = new Set([...props.teams, ...bars.value.map(row => row.team)]);
  return [...teams].flatMap(team => {
    const rows = bars.value.filter(row => row.team === team);
    return rows.length ? [{ key:team ?? "unknown", heading:team ? labelTeam(team) : "队伍未知", rows, option:options(rows), team }] : [];
  });
});
</script>

<template>
  <section class="class-bars" :aria-label="label">
    <div class="bar-controls">
      <slot name="controls" />
      <button type="button" @click="visible = new Set(typeKeys)">全选类型</button>
      <button type="button" @click="visible.clear()">清空类型</button>
    </div>
    <p v-if="$slots.hint"><slot name="hint" /></p>
    <div class="legend" role="group" :aria-label="label + '兵种筛选'">
      <button v-for="group in compositionGroups" :key="group.key" type="button"
        :aria-pressed="visible.has(group.key)" @click="toggle(group.key)">
        <i :style="{ background:group.color }" aria-hidden="true" />{{ group.name }}
      </button>
    </div>
    <p v-if="!rows.length">暂无可显示的玩家。</p>
    <template v-else>
      <div v-for="panel in panels" :key="panel.key">
        <h4 v-if="panel.heading" :style="{borderColor:teamColor(panel.team)}">{{ panel.heading }}</h4>
        <EChart animated-updates :option="panel.option" :height="panel.rows.length * 26 + 46"
          :label="[label, panel.heading, metric].filter(Boolean).join(' · ')" @select="isolate" />
        <template v-for="row in panel.rows" :key="row.id">
          <p v-if="row.note">{{ row.name }} · {{ row.note }}</p>
        </template>
      </div>
    </template>
  </section>
</template>

<style scoped>
.class-bars { font-variant-numeric:tabular-nums; }
/* 悬浮内容由 ECharts 插入图表容器。 */
.class-bars :deep(.field-tip) {
  max-width:min(28em, 70vw); white-space:normal; overflow-wrap:anywhere; line-height:1.45;
  font-variant-numeric:tabular-nums;
}
.class-bars :deep(.field-tip-heading), .class-bars :deep(.field-tip-summary) {
  display:flex; justify-content:space-between; align-items:baseline; gap:1.2em;
}
.class-bars :deep(.field-tip-heading span), .class-bars :deep(.field-tip-summary) { color:var(--bax-muted); }
.class-bars :deep(.field-tip-heading span), .class-bars :deep(.field-tip-summary span) { white-space:nowrap; }
.class-bars :deep(.field-tip-summary) { margin-top:.25em; }
.class-bars :deep(.field-tip-summary b) { color:var(--bax-fg); }
.class-bars :deep(.field-tip-list) {
  margin-top:.5em; border-top:1px solid var(--bax-border); padding-top:.35em; max-height:36vh; overflow:auto;
}
.class-bars :deep(.field-tip-list table) { width:100%; border-collapse:collapse; }
.class-bars :deep(.field-tip-list td) { padding:.18em 0; vertical-align:baseline; }
.class-bars :deep(.field-tip-list td:first-child) { padding-right:1.1em; }
.class-bars :deep(.field-tip-list td + td) { width:1%; text-align:right; white-space:nowrap; }
.class-bars :deep(.field-tip-list td:last-child) { padding-left:.45em; color:var(--bax-soft); }

.bar-controls, .legend { display:flex; align-items:center; flex-wrap:wrap; gap:8px; }
.bar-controls { margin-top:16px; font-size:calc(12px * var(--bax-font-scale)); }
.bar-controls :slotted(h3) { margin:0 auto 0 0; }
.bar-controls :slotted(label) { display:flex; align-items:center; gap:8px; }
.legend { gap:4px 12px; margin:8px 0; }
.legend button { display:inline-flex; align-items:center; gap:5px; border:0; background:transparent; padding:4px 0; color:var(--bax-fg); font-size:calc(12px * var(--bax-font-scale)); }
.legend button[aria-pressed=false] { color:var(--bax-muted); text-decoration:line-through; }
.legend i { width:10px; height:10px; flex:none; border-radius:min(2px, var(--bax-radius-xs)); }
.legend button[aria-pressed=false] i { opacity:.3; }
.legend button:focus-visible { outline:2px solid var(--bax-accent); outline-offset:3px; }
h4 { border-inline-start:3px solid; padding-inline-start:7px; margin:12px 0 4px; }
p { color:var(--bax-muted); font-size:calc(12px * var(--bax-font-scale)); }
</style>
