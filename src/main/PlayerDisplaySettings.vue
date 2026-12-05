<script setup lang="ts">
import { computed, ref, shallowRef, watch } from "vue";
import { commands, errorText, useSnapshot } from "../shared/engine";
import { badgeGroups, badgeNames, displayPages, displaySettings, displaySettingsKey, featureName, overlayModes,
  pageRating, placement, ratingModes, type DisplayPage, type DisplaySettings, type PageOverride } from "../shared/player-display";
import PlayerDisplayOverrides from "./PlayerDisplayOverrides.vue";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import type { StrengthRating } from "../shared/bindings/StrengthRating";

const snapshot = useSnapshot();
const form = shallowRef(displaySettings(snapshot.value));
const saving = ref(false);
const failure = ref("");
watch(() => displaySettings(snapshot.value), next => {
  if (!saving.value) form.value = next;
});
async function save(next: DisplaySettings) {
  if (!snapshot.value || saving.value) return;
  saving.value = true;
  failure.value = "";
  form.value = next;
  try {
    await commands.setUiSetting(displaySettingsKey, next);
  } catch (error) {
    form.value = displaySettings(snapshot.value);
    failure.value = errorText(error);
  } finally {
    saving.value = false;
  }
}
function enabled(key: string) { return !form.value.hidden.includes(key); }
function toggle(keys: string[], event: Event) {
  const checked = (event.target as HTMLInputElement).checked;
  const hidden = new Set(form.value.hidden);
  for (const key of keys) {
    if (checked) hidden.delete(key);
    else hidden.add(key);
  }
  void save({ ...form.value, hidden: [...hidden] });
}
function setOverride(page: DisplayPage, options: PageOverride) {
  const pages = { ...form.value.pages };
  if (Object.keys(options).length) pages[page] = options;
  else delete pages[page];
  void save({ ...form.value, pages });
}
const page = ref<Exclude<DisplayPage, "overlay">>("match");
const otherPages = (Object.keys(displayPages) as DisplayPage[]).filter(id => id !== "overlay");
const exceptions = computed(() => otherPages.filter(id => form.value.pages[id]));
const exampleStrength: StrengthRating = { grade: "B+", score: 67, style: "frontline", smurf: false, matches: 12, summaries: 0, career: true };
const exampleMode = computed(() => pageRating(form.value, "overlay"));
const exampleRating = computed(() => exampleMode.value === "strength" ? exampleStrength : exampleMode.value === "maggot" ? "3.8 大腿" : undefined);
const exampleKeys = ["unitPreference", "疑", "标", "车"];
const exampleRow = computed(() => exampleKeys.filter(key => placement(form.value, "overlay", key) === "row"));
const exampleCard = computed(() => {
  const labels = exampleKeys.filter(key => placement(form.value, "overlay", key) === "hover").map(featureName);
  if (form.value.overlay === "compact" && exampleMode.value === "strength") labels.unshift("前线型");
  return labels;
});
</script>

<template>
  <section id="player-display" class="card display-card" aria-labelledby="player-display-heading">
    <h2 id="player-display-heading">玩家信息显示</h2>
    <fieldset class="settings-body" :disabled="!snapshot || saving">
      <div class="display-grid">
        <div class="global-settings">
          <h3>全局显示</h3>
          <fieldset class="rating-choice">
            <legend>玩家评级</legend>
            <div class="segments">
              <label v-for="(label, mode) in ratingModes" :key="mode">
                <input type="radio" name="global-rating" :checked="form.rating === mode" @change="save({ ...form, rating: mode })" />
                <span>{{ label }}</span>
              </label>
            </div>
          </fieldset>
          <div class="groups">
            <div v-for="group in badgeGroups" :key="group.name" class="group">
              <label class="group-toggle">
                <input type="checkbox" :checked="group.symbols.every(enabled)"
                  :indeterminate="group.symbols.some(enabled) && !group.symbols.every(enabled)" @change="toggle(group.symbols, $event)" />
                {{ group.name }}
              </label>
              <details v-if="group.symbols.length > 1">
                <summary :aria-label="`细调${group.name}标签`">{{ group.symbols.join(" · ") }}</summary>
                <div class="members">
                  <label v-for="symbol in group.symbols" :key="symbol">
                    <input type="checkbox" :checked="enabled(symbol)" @change="toggle([symbol], $event)" />
                    <span>{{ symbol }} · {{ badgeNames[symbol] }}</span>
                  </label>
                </div>
              </details>
              <small v-else>{{ group.symbols[0] }} · BATrace</small>
            </div>
            <div class="group">
              <label class="group-toggle" title="场均出兵价值占比超过兵种高值门槛时显示。多项超过时，取占比与门槛比值最高的一项。"><input type="checkbox" :checked="enabled('unitPreference')" @change="toggle(['unitPreference'], $event)" />单位偏好</label>
              <small>兵种标签</small>
            </div>
          </div>
        </div>

        <div class="overlay-settings">
          <h3>悬浮窗</h3>
          <div class="segments" role="radiogroup" aria-label="悬浮窗显示模式">
            <label v-for="(label, mode) in overlayModes" :key="mode">
              <input type="radio" name="overlay-mode" :checked="form.overlay === mode" @change="save({ ...form, overlay: mode })" /><span>{{ label }}</span>
            </label>
          </div>
          <p class="mode-hint" v-if="form.overlay === 'compact'">昵称旁保留评级和已开启的「挂、疑、标」，其余已开启的信息可悬停查看。</p>
          <p class="mode-hint" v-else-if="form.overlay === 'custom'">可单独指定评级，以及每个标签出现的位置。</p>
          <p class="mode-hint" v-else>昵称旁使用全局选择的评级和标签。</p>
          <div class="preview" aria-label="悬浮窗昵称示例">
            <small>昵称预览</small>
            <div class="sample-row">
              <strong>北辰</strong>
              <span v-for="key in exampleRow" :key="key" class="sample-badge" :data-kind="key" :title="featureName(key)">{{ key === "unitPreference" ? "侦" : key }}</span>
              <PlayerRatingBadge compact :grade-only="form.overlay === 'compact'" :rating="exampleRating" />
            </div>
            <p v-if="exampleCard.length" class="sample-card"><span>昵称卡</span>{{ exampleCard.join(" · ") }}</p>
          </div>
        </div>
      </div>
      <div v-if="form.overlay === 'custom'" class="custom-overlay">
        <h4>悬浮窗自定义</h4>
        <PlayerDisplayOverrides page="overlay" :settings="form" @change="setOverride('overlay', $event)" />
      </div>
      <details class="page-exceptions">
        <summary><strong>页面例外</strong><small>{{ exceptions.length ? exceptions.map(id => displayPages[id]).join("、") : "其余页面均跟随全局" }}</small></summary>
        <div class="page-picker" role="group" aria-label="选择例外页面">
          <button v-for="id in otherPages" :key="id" type="button" :aria-pressed="page === id" @click="page = id">{{ displayPages[id] }}</button>
        </div>
        <PlayerDisplayOverrides :page="page" :settings="form" @change="setOverride(page, $event)" />
      </details>
    </fieldset>
    <p v-if="failure" class="error" role="alert">{{ failure }}</p>
  </section>
</template>

<style scoped>
.display-card { container-type:inline-size; scroll-margin-block:12px; }
fieldset { border:0; padding:0; margin:0; min-width:0; }
.display-grid { display:grid; grid-template-columns:minmax(0,1.05fr) minmax(0,1fr); gap:clamp(18px,4%,40px); }
h3 { font-size:1.02em; margin:0 0 12px; }
h4 { margin:0; }
.rating-choice legend { float:left; margin:5px 12px 4px 0; padding:0; }
.segments { display:inline-flex; flex-wrap:wrap; gap:2px; padding:2px; border:1px solid var(--bax-border); border-radius:var(--bax-radius-sm); }
.segments label { position:relative; cursor:pointer; }
.segments input { position:absolute; opacity:0; width:1px; height:1px; }
.segments span { display:block; padding:4px 10px; border-radius:var(--bax-radius-xs); color:var(--bax-muted); }
.segments input:checked + span, .page-picker [aria-pressed="true"] { color:var(--bax-fg); background:var(--bax-selected-bg); box-shadow:inset 0 -2px 0 var(--bax-selected-edge); }
.segments input:focus-visible + span { outline:2px solid var(--bax-accent); outline-offset:2px; }
.groups { margin-top:10px; }
.group { display:grid; grid-template-columns:auto minmax(0,1fr); align-items:baseline; gap:8px; border-top:1px solid var(--bax-border); padding:7px 0; }
.group-toggle, .members label { display:inline-flex; align-items:center; gap:7px; cursor:pointer; }
.group input { accent-color:var(--bax-accent); margin:0; }
.group small, .group summary { text-align:right; color:var(--bax-muted); }
.group summary, .page-exceptions summary { cursor:pointer; }
.members { display:grid; gap:7px; margin-top:7px; }
.overlay-settings { border-inline-start:1px solid var(--bax-border); padding-inline-start:clamp(16px,5%,26px); }
.mode-hint, .sample-card { color:var(--bax-muted); font-size:.9em; line-height:1.5; }
.mode-hint { margin:10px 0; }
.preview { background:var(--bax-surface-2); border:1px solid var(--bax-border); border-inline-start:3px solid var(--bax-selected-edge); border-radius:var(--bax-radius-sm); padding:10px 12px; }
.preview > small, .page-exceptions small { color:var(--bax-muted); }
.sample-row { display:flex; flex-wrap:wrap; align-items:center; gap:4px; margin-top:5px; font-variant-numeric:tabular-nums; }
.sample-row strong { margin-inline-end:5px; }
.sample-badge { display:inline-grid; place-items:center; width:1.45em; height:1.45em; border:1px solid currentColor; border-radius:3px; color:var(--bax-badge); font-size:.86em; line-height:1; }
.sample-badge[data-kind="车"] { color:var(--bax-info); }
.sample-badge[data-kind="unitPreference"] { color:var(--bax-unit-preference); }
.sample-card { display:flex; gap:8px; border-top:1px solid var(--bax-border); padding-top:7px; margin:8px 0 0; }
.sample-card span { flex:none; }
.page-exceptions, .custom-overlay { margin-top:14px; border-top:1px solid var(--bax-border); padding-top:12px; }
.page-exceptions summary small { margin-inline-start:10px; }
.page-picker { display:flex; flex-wrap:wrap; gap:4px; margin:12px 0 0; }
@container (max-width:670px) {
  .display-grid { grid-template-columns:minmax(0,1fr); gap:14px; }
  .overlay-settings { border-inline-start:0; border-top:1px solid var(--bax-border); padding:12px 0 0; }
}
</style>
