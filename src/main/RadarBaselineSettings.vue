<script setup lang="ts">
import { computed, nextTick, onMounted, ref, shallowRef } from "vue";
import { commands, errorText, useSnapshot, type RadarDistributions } from "../shared/engine";
import { useRadarBaselines } from "../shared/settings";
import { calibratedAxes, combatAxes, preferenceAxes, radarFieldKey, validRadarAxis, writeRadarAxis, type RadarAxis, type RadarField } from "../shared/player-analysis";
import RadarDistributionCurve from "./RadarDistributionCurve.vue";

const groups = [{ title: "作战效能", axes: combatAxes }, { title: "单位偏好", axes: preferenceAxes }];
const defaults = [...combatAxes, ...preferenceAxes];
const columns = [
  { field: "low", label: "低值" }, { field: "median", label: "参考线" }, { field: "base", label: "高值门槛" },
] as const;
const saved = useRadarBaselines(useSnapshot());
const current = computed(() => Object.fromEntries(calibratedAxes(defaults, saved.value).map(a => [a.key, a])));
const edits = ref<Record<string, string>>({});
const selectedKey = ref("recon");
const selected = computed(() => defaults.find(a => a.key === selectedKey.value)!);
const group = computed(() => selected.value.symbol ? groups[1] : groups[0]);
const busy = ref(false);
const message = ref("");
const failed = ref(false);
const expanded = ref(false);
const distributions = shallowRef<RadarDistributions>();
const loading = ref(false);
const loadError = ref("");
const sample = computed(() => distributions.value?.[selectedKey.value]);
async function loadArchive() {
  if (loading.value) return;
  loading.value = true;
  loadError.value = "";
  try { distributions.value = await commands.radarDistributions(); }
  catch (error) { loadError.value = errorText(error); }
  finally { loading.value = false; }
}
function toggleExpanded() {
  expanded.value = !expanded.value;
  if (expanded.value && !distributions.value) void loadArchive();
}
onMounted(async () => {
  if (location.hash === "#radar-heading") {
    await nextTick();
    document.getElementById("radar-heading")?.closest("section")?.scrollIntoView({ block: "start" });
  }
});

const rounded = (value: number) => Number(value.toFixed(2));
function inputValue(axis: RadarAxis, field: RadarField) {
  const value = current.value[axis.key][field];
  // Always show a precision that can be entered back while retaining the exact sample default.
  return edits.value[radarFieldKey(axis, field)] ?? (value === axis[field] ? rounded(value) : value);
}
function numeric(axis: RadarAxis, field: RadarField) {
  const text = edits.value[radarFieldKey(axis, field)];
  if (text == null) return current.value[axis.key][field];
  if (!text.trim()) return NaN;
  const value = Number(text);
  if (value === rounded(axis[field])) return axis[field];
  return value;
}
const drafts = computed(() => Object.fromEntries(defaults.map(axis => {
  const low = numeric(axis, "low"), base = numeric(axis, "base");
  let median = numeric(axis, "median");
  // The displayed endpoints can be rounded a few thousandths outside the measured bounds.
  if (edits.value[radarFieldKey(axis,"median")] != null && Number.isFinite(median)) {
    if (median === rounded(low)) median = low;
    else if (median === rounded(base)) median = base;
  }
  return [axis.key, { ...axis, low, median, base }];
})));
const draft = computed(() => drafts.value[selectedKey.value]);
const changed = computed(() => defaults.some(a => columns.some(({field}) => drafts.value[a.key][field] !== current.value[a.key][field])));
const invalidAxes = computed(() => defaults.filter(a => !validRadarAxis(drafts.value[a.key])));
const canReset = computed(() => changed.value || defaults.some(a => columns.some(({field}) =>
  radarFieldKey(a,field) in saved.value)));
function edit(field: RadarField, text: string) {
  edits.value[radarFieldKey(selected.value,field)] = text;
  message.value = "";
}
function restoreSelected() {
  for (const {field} of columns) {
    edit(field, String(rounded(selected.value[field])));
  }
}
async function persist(reset: boolean) {
  if (busy.value || (!reset && (invalidAxes.value.length || !changed.value))) return;
  const values = { ...saved.value };
  for (const axis of defaults) writeRadarAxis(values, axis, reset ? axis : drafts.value[axis.key]);
  busy.value = true;
  try {
    await commands.setUiSetting("ui.radarBaselines", values);
    edits.value = {};
    failed.value = false;
    message.value = reset ? "已恢复全部默认基准" : "已保存雷达图基准";
  } catch (error) {
    failed.value = true;
    message.value = errorText(error);
  } finally { busy.value = false; }
}
</script>

<template>
  <section class="card radar-settings" aria-labelledby="radar-heading">
    <header class="radar-header">
      <h2 id="radar-heading">玩家雷达图基准</h2>
      <button type="button" :aria-expanded="expanded" :aria-controls="expanded ? 'radar-baseline-panel' : undefined"
        aria-labelledby="radar-disclosure-label radar-heading" @click="toggleExpanded">
        <span id="radar-disclosure-label">{{ expanded ? '收起' : '展开' }}</span>
        <span class="chevron" aria-hidden="true"></span>
      </button>
    </header>
    <div v-if="expanded" id="radar-baseline-panel">
      <div class="switches">
        <div class="groups" role="group" aria-label="雷达图类型">
          <button v-for="g in groups" :key="g.title" type="button" :aria-pressed="group === g"
            @click="group !== g && (selectedKey = g.axes[0].key)">{{ g.title }}</button>
        </div>
        <button type="button" class="refresh" :disabled="loading" @click="loadArchive">{{ loading ? '正在读取…' : '刷新本机分布' }}</button>
      </div>
      <div class="axes" role="group" :aria-label="group.title+'指标'">
        <button v-for="axis in group.axes" :key="axis.key" type="button" :aria-pressed="selectedKey===axis.key"
          @click="selectedKey=axis.key">{{ axis.label }}</button>
      </div>
      <form @submit.prevent="persist(false)">
        <div class="workspace">
          <div class="plot">
            <p v-if="loadError" class="error" role="status">读取本机分布失败：{{ loadError }}</p>
            <RadarDistributionCurve v-if="sample?.values.length" :key="selectedKey" :axis="selected" :draft="draft"
              :sample="sample" :disabled="busy" @adjust="(field, value) => edit(field,String(value))" />
            <p v-else-if="!loadError" class="hint empty" role="status">{{ loading ? '正在统计本机排位战报…' : '本机暂无该指标的有效排位战报。' }}</p>
          </div>
          <fieldset :disabled="busy">
            <legend>{{ selected.label }}基准 <small>{{ selected.unit }}</small></legend>
            <label v-for="col in columns" :key="col.field">
              <span>{{ col.label }}</span>
              <input type="number" required step="any" inputmode="decimal"
                min="0" :max="selected.unit==='%' ? 100 : undefined" :aria-label="group.title+' · '+selected.label+' · '+col.label"
                :aria-invalid="!validRadarAxis(draft)" :aria-describedby="!validRadarAxis(draft) ? 'radar-range-error' : undefined"
                :value="inputValue(selected,col.field)" @input="edit(col.field,($event.target as HTMLInputElement).value)" />
            </label>
            <p v-if="!validRadarAxis(draft)" id="radar-range-error" class="error" role="status">低值须 ≥ 0，高值须大于低值，参考线须在两者之间{{ selected.unit==='%' ? '，百分比上限为 100%' : '' }}。</p>
            <p class="hint default-values">默认 P10 / P50 / P90<br><b>{{ rounded(selected.low) }} / {{ rounded(selected.median) }} / {{ rounded(selected.base) }}</b> · 样本 {{ selected.key==='recon' ? 'B' : 'A' }}</p>
            <button type="button" class="reset-axis" :disabled="columns.every(c => draft[c.field]===selected[c.field])" @click="restoreSelected">还原此轴</button>
          </fieldset>
        </div>
        <p class="hint note">每名玩家按有效排位取场均。拖动三条线上的圆点可预览{{ selected.symbol ? '，保存后的高值门槛也用于单位偏好标签' : '' }}。</p>
        <div class="actions">
          <button class="primary" type="submit" :disabled="busy || !changed || !!invalidAxes.length">保存基准</button>
          <button type="button" :disabled="busy || !canReset" @click="persist(true)">全部恢复默认</button>
          <span v-if="invalidAxes.length" role="status" class="error">请检查{{ invalidAxes.map(a=>a.label).join('、') }}。</span>
          <span v-else role="status" :class="failed ? 'error' : 'hint'">{{ message || (changed ? '有未保存的更改' : '') }}</span>
        </div>
      </form>
    </div>
  </section>
</template>

<style scoped>
.radar-settings { container-type:inline-size; font-variant-numeric:tabular-nums; }
.radar-header { display:flex; align-items:center; justify-content:space-between; gap:12px; }
.radar-header h2 { margin:0; }
.radar-header button { display:inline-flex; align-items:center; gap:8px; }
.chevron { width:.5em; height:.5em; border:solid currentColor; border-width:0 1.5px 1.5px 0; transform:translateY(-.12em) rotate(45deg); }
[aria-expanded=true] .chevron { transform:translateY(.12em) rotate(225deg); }
#radar-baseline-panel { margin-top:calc(12px * var(--bax-density)); }
.switches,.groups,.axes,.actions { display:flex; align-items:center; gap:8px; flex-wrap:wrap; }
.switches { justify-content:space-between; padding-bottom:10px; border-bottom:1px solid var(--bax-border); }
.groups { gap:3px; }
.groups button[aria-pressed=true] { color:var(--bax-accent-text); border-color:var(--bax-accent); background:var(--bax-selected-bg); }
.axes { margin:10px 0 16px; gap:4px; }
.axes button { padding:4px 10px; color:var(--bax-muted); background:transparent; border-color:transparent; }
.axes button[aria-pressed=true] { color:var(--bax-fg); border-color:var(--bax-border); background:var(--bax-surface-2); }
.workspace { display:grid; grid-template-columns:minmax(0,1fr) 14em; gap:24px; }
.plot { min-width:0; }
.empty { display:grid; min-height:145px; place-content:center; border:1px dashed var(--bax-border); }
fieldset { border:0; border-left:1px solid var(--bax-border); margin:0; padding:0 0 0 18px; min-width:0; }
legend { float:left; width:100%; padding:0; margin-bottom:10px; font-weight:600; }
legend small { color:var(--bax-muted); font-weight:400; }
label { clear:both; display:grid; grid-template-columns:1fr minmax(0,6.25em); align-items:center; gap:8px; margin-bottom:6px; }
input { text-align:right; font:inherit; font-variant-numeric:tabular-nums; }
input { min-width:0; width:100%; padding:4px 8px; min-height:30px; border:1px solid var(--bax-border); border-radius:var(--bax-radius-sm); background:var(--bax-surface-2); color:var(--bax-fg); }
input:focus-visible { outline:2px solid var(--bax-accent); outline-offset:1px; }
input[aria-invalid=true] { border-color:var(--bax-bad); }
input::-webkit-inner-spin-button { appearance:none; }
.default-values { margin:12px 0 6px; line-height:1.65; }
.default-values b { font-weight:500; color:var(--bax-fg); }
.reset-axis,.refresh { font-size:calc(12px * var(--bax-font-scale)); }
.note { margin:14px 0 10px; }
.actions { padding-top:10px; border-top:1px solid var(--bax-border); }
@container(max-width:42em) {
  .workspace { grid-template-columns:minmax(0,1fr); gap:14px; }
  fieldset { border-left:0; padding:12px 0 0; border-top:1px solid var(--bax-border); display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:6px 12px; }
  legend { float:none; grid-column:1/-1; margin:0; }
  label { display:flex; flex-direction:column; align-items:stretch; gap:4px; margin:0; }
  .default-values,fieldset .error { grid-column:1/-1; margin:2px 0; }
  .reset-axis { justify-self:start; grid-column:1/-1; }
}
</style>
