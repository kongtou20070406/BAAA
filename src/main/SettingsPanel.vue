<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";

import {
  type Appearance,
  type ColorKey,
  colorSlots,
  colorVars,
  densities,
  type Density,
  clampFontScale,
  fontScaleRange,
  isDefaultAppearance,
  normalizeAppearance,
  parseCssColor,
  toHex,
  worstContrast,
} from "../shared/appearance";
import { commands, errorText, useAppStatus, useSnapshot, type SourceCheck } from "../shared/engine";
import { AR_TOGGLE_HOTKEY, type ByokAdvisorSettings, type DiagSettings, type Hotkeys, saveSetting, useSetting } from "../shared/settings";
import { appearanceRevision } from "../shared/skin";
import { type SkinId, skins } from "../shared/skins";
import PlayerDisplaySettings from "./PlayerDisplaySettings.vue";
import ReportColorSettings from "./ReportColorSettings.vue";
import RadarBaselineSettings from "./RadarBaselineSettings.vue";
import LogDirectory from "./LogDirectory.vue";

const sourceChecks = ref<SourceCheck[] | null>(null);
const sourcesBusy = ref(false);
const sourcesError = ref("");
async function checkSources() {
  if (sourcesBusy.value) return;
  sourcesBusy.value = true;
  sourcesError.value = "";
  try { sourceChecks.value = await commands.checkDataSources(); }
  catch (error) { sourcesError.value = errorText(error); }
  finally { sourcesBusy.value = false; }
}
const snapshot = useSnapshot();
const status = useAppStatus();
const dataSources = useSetting(snapshot, "ui.dataSources");
async function changeSystemProxy(event: Event) {
  const input = event.target as HTMLInputElement;
  const useSystemProxy = input.checked;
  sourceChecks.value = null;
  sourcesError.value = "";
  await run(
    () => saveSetting(dataSources.value, "ui.dataSources", { useSystemProxy }),
    useSystemProxy ? "已开启系统代理（立即生效）" : "已关闭系统代理（立即生效）",
  );
}
const gameLifecycle = useSetting(snapshot, "ui.gameLifecycle");
const gameAutostart = ref(false);
const autostartBusy = ref(true);
const lifecycleError = ref("");
onMounted(async () => {
  try { gameAutostart.value = await commands.getGameAutostart(); }
  catch (error) { lifecycleError.value = errorText(error); }
  finally { autostartBusy.value = false; }
});
async function changeAutostart(event: Event) {
  const input = event.target as HTMLInputElement;
  const enabled = input.checked;
  autostartBusy.value = true;
  lifecycleError.value = "";
  try {
    await commands.setGameAutostart(enabled);
    gameAutostart.value = enabled;
  } catch (error) {
    input.checked = gameAutostart.value;
    lifecycleError.value = errorText(error);
  } finally { autostartBusy.value = false; }
}
const update = computed(() => status.value?.update);
const updateBusy = computed(() => ["checking", "downloading", "installing"].includes(update.value?.state ?? ""));
const matchActive = computed(() => {
  const s = snapshot.value;
  return !!s && ((!!s.replay && !s.log.selectedFile) ||
    (!!s.current && s.current.phase !== "ended" && s.current.connection !== "disconnected"));
});
const savingUpdateMode = ref(false);
async function changeUpdateMode(event: Event) {
  const input = event.target as HTMLInputElement;
  savingUpdateMode.value = true;
  updateError.value = "";
  try { await commands.setAutomaticUpdates(input.checked); }
  catch (error) { input.checked = update.value?.automatic ?? false; updateError.value = errorText(error); }
  finally { savingUpdateMode.value = false; }
}
const updateError = ref("");
async function updateAction(action: () => Promise<void>) {
  updateError.value = "";
  try { await action(); } catch (error) { updateError.value = errorText(error); }
}
const appearance = useSetting(snapshot, "ui.overlay");
const overlaySliders = [
  { key: "scale", label: "缩放", min: 80, max: 150, step: 5 },
  { key: "opacity", label: "背景不透明度", min: 30, max: 100, step: 1 },
  { key: "fadePosition", label: "渐变起点位置", min: 0, max: 100, step: 1 },
  { key: "fadeEndOpacity", label: "渐变末端不透明度", min: 0, max: 100, step: 1 },
] as const;
function changeWidth(event: Event) {
  const input = event.target as HTMLInputElement;
  if (!input.value || !input.validity.valid) {
    input.value = String(appearance.value.width);
    return;
  }
  void run(() => saveSetting(appearance.value, "ui.overlay", { width: input.valueAsNumber }));
}
const alerts = useSetting(snapshot, "ui.alerts");
const hotkeys = useSetting(snapshot, "ui.hotkeys");
const compliance = useSetting(snapshot, "ui.compliance");
const byokAdvisor = useSetting(snapshot, "ui.byokAdvisor");
const byokProvider = ref<ByokAdvisorSettings["provider"]>("openai");
const byokBaseUrl = ref("");
const byokModel = ref("");
const byokApiKey = ref("");
watch(
  byokAdvisor,
  (val) => {
    byokProvider.value = val.provider;
    byokBaseUrl.value = val.baseUrl;
    byokModel.value = val.model;
    byokApiKey.value = val.apiKey;
  },
  { immediate: true },
);
function onByokProviderChange() {
  if (byokProvider.value === "gemini") {
    byokBaseUrl.value = "https://generativelanguage.googleapis.com";
    byokModel.value = "gemini-2.5-flash";
  } else if (byokProvider.value === "ollama") {
    byokBaseUrl.value = "http://127.0.0.1:11434";
    byokModel.value = "qwen2.5:7b";
  } else {
    byokBaseUrl.value = "https://api.openai.com/v1";
    byokModel.value = "gpt-4o-mini";
  }
}
const saveByokConfig = () =>
  run(() =>
    saveSetting(byokAdvisor.value, "ui.byokAdvisor", {
      provider: byokProvider.value,
      baseUrl: byokBaseUrl.value.trim(),
      model: byokModel.value.trim(),
      apiKey: byokApiKey.value.trim(),
    }),
  );
const skin = useSetting(snapshot, "ui.skin");
const skinSettings = computed(() => normalizeAppearance(skin.value));
const currentSkin = computed(() => skinSettings.value.id);
const currentSkinName = computed(() => skins.find((s) => s.id === currentSkin.value)?.name ?? "");
const message = ref<{ ok: boolean; text: string } | null>(null);

async function run(action: () => Promise<void>, done = "已保存") {
  try {
    await action();
    message.value = { ok: true, text: done };
  } catch (error) {
    message.value = { ok: false, text: errorText(error) };
  }
}

// ---------------------------------------------------------------- 皮肤与个人调整

const saveAppearance = (patch: Partial<Appearance>, done = "已保存") =>
  run(() => saveSetting(skinSettings.value, "ui.skin", patch), done);

const chooseSkin = (id: SkinId) => saveAppearance({ id }, "已切换皮肤");

const rootVar = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** 当前皮肤上每个颜色的实际取值（改过的，或者皮肤自带的），以及作文字时对比度不足的提示。 */
const colorRows = computed(() => {
  // 依赖外观：皮肤或颜色变了以后重新从变量取值
  void appearanceRevision.value;
  const own = skinSettings.value.colors[skinSettings.value.id] ?? {};
  const grounds = { bg: rootVar("--bax-bg-rgb"), surface: rootVar("--bax-surface"), surface2: rootVar("--bax-surface-2") };
  return colorSlots.map((slot) => {
    const custom = own[slot.key];
    const parsed = parseCssColor(custom ?? rootVar(slot.vars[0]));
    const value = parsed ? toHex(parsed) : "#000000";
    // 作文字时的颜色可能是另一个变量（强调色文字），对比度按它算
    const text = parseCssColor(custom ?? rootVar("text" in slot ? slot.text : slot.vars[0]));
    const ratio = worstContrast(text ? toHex(text) : value, grounds);
    return { key: slot.key, name: slot.name, usage: slot.usage, value, custom: custom != null, low: ratio != null && ratio < 4.5 ? ratio : null };
  });
});

function setColor(key: ColorKey, value: string | null) {
  const id = skinSettings.value.id;
  const own = { ...skinSettings.value.colors[id] };
  if (value == null) delete own[key];
  else own[key] = value;
  const colors = { ...skinSettings.value.colors, [id]: own };
  if (Object.keys(own).length === 0) delete colors[id];
  return saveAppearance({ colors }, value == null ? "已恢复皮肤颜色" : "已保存");
}

const setFontScale = (value: string) => saveAppearance({ fontScale: clampFontScale(Number(value)) });
const setDensity = (density: Density) => saveAppearance({ density });

/** 恢复当前皮肤的颜色和字号、间距；其他皮肤上改过的颜色保留。 */
function resetAppearance() {
  const colors = { ...skinSettings.value.colors };
  delete colors[skinSettings.value.id];
  return saveAppearance({ colors, fontScale: 1, density: "standard" }, "已恢复默认外观");
}

// ---------------------------------------------------------------- 快捷键

const toggleOverlayKey = ref("");
const toggleLockKey = ref("");
const toggleUnitLookupKey = ref("");
const toggleMapBriefKey = ref("");
const triggerRadarPacerKey = ref("");
const recordingSlot = ref<keyof Hotkeys | null>(null);
watch(
  hotkeys,
  (value) => {
    toggleOverlayKey.value = value.toggleOverlay;
    toggleLockKey.value = value.toggleLock;
    toggleUnitLookupKey.value = value.toggleUnitLookup;
    toggleMapBriefKey.value = value.toggleMapBrief;
    triggerRadarPacerKey.value = value.triggerRadarPacer;
  },
  { immediate: true },
);

const hotkeyRefs: Record<keyof Hotkeys, typeof toggleOverlayKey> = {
  toggleOverlay: toggleOverlayKey,
  toggleLock: toggleLockKey,
  toggleUnitLookup: toggleUnitLookupKey,
  toggleMapBrief: toggleMapBriefKey,
  triggerRadarPacer: triggerRadarPacerKey,
};

function formatRecordedShortcut(event: KeyboardEvent): string | null {
  const key = event.key;
  if (key === "Control" || key === "Alt" || key === "Shift" || key === "Meta") return null;
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  if (event.metaKey) parts.push("Super");
  let main = "";
  if (/^[a-zA-Z]$/.test(key)) main = key.toUpperCase();
  else if (/^[0-9]$/.test(key)) main = key;
  else if (/^F([1-9]|1[0-2])$/i.test(key)) main = key.toUpperCase();
  else if (key === " ") main = "Space";
  else if (["Tab", "Enter", "Home", "End", "PageUp", "PageDown", "Insert"].includes(key)) main = key;
  else return null;
  if (!parts.length && !/^F([1-9]|1[0-2])$/.test(main)) return null;
  parts.push(main);
  return parts.join("+");
}

function captureHotkey(event: KeyboardEvent, slot: keyof Hotkeys) {
  if (event.key === "Escape") {
    recordingSlot.value = null;
    (event.target as HTMLInputElement | null)?.blur();
    return;
  }
  if (event.key === "Backspace" || event.key === "Delete") {
    hotkeyRefs[slot].value = "";
    recordingSlot.value = null;
    return;
  }
  const combo = formatRecordedShortcut(event);
  if (!combo) return;
  hotkeyRefs[slot].value = combo;
  recordingSlot.value = null;
}

const saveHotkeys = () =>
  run(() =>
    saveSetting(hotkeys.value, "ui.hotkeys", {
      toggleOverlay: toggleOverlayKey.value.trim(),
      toggleLock: toggleLockKey.value.trim(),
      toggleUnitLookup: toggleUnitLookupKey.value.trim(),
      toggleMapBrief: toggleMapBriefKey.value.trim(),
      triggerRadarPacer: triggerRadarPacerKey.value.trim(),
    }),
  );

const resetHotkeys = () =>
  run(() =>
    saveSetting(hotkeys.value, "ui.hotkeys", {
      toggleOverlay: "Ctrl+Alt+B",
      toggleLock: "Ctrl+Alt+L",
      toggleUnitLookup: "Ctrl+Alt+U",
      toggleMapBrief: "Ctrl+Alt+M",
      triggerRadarPacer: "Ctrl+Alt+R",
    }),
    "已恢复默认快捷键",
  );

// ---------------------------------------------------------------- 诊断

const diag = useSetting(snapshot, "ui.diag");
const diagLevels = [
  { level: "off", label: "关闭" },
  { level: "standard", label: "标准" },
  { level: "verbose", label: "详细（复现问题时打开）" },
] as const;
const setDiagLevel = (level: DiagSettings["level"]) =>
  run(() => saveSetting(diag.value, "ui.diag", { level }));

async function exportDiag() {
  try {
    const path = await commands.exportDiag();
    message.value = { ok: true, text: `诊断包已导出：${path}` };
  } catch (error) {
    message.value = { ok: false, text: errorText(error) };
  }
}
</script>

<template>
  <section v-if="update" id="app-update" class="card" tabindex="-1">
    <h2>应用更新</h2>
    <p>BAAA {{ update.currentVersion }} · {{ update.build }}</p>
    <label v-if="update.canInstall" class="row">
      <input type="checkbox" :checked="update.automatic" :disabled="savingUpdateMode" @change="changeUpdateMode" />
      自动更新
    </label>
    <p role="status" aria-live="polite" :class="update.state === 'error' ? 'error' : 'hint'">{{ update.message }}</p>
    <p v-if="update.state === 'downloading'" class="hint num">
      已下载 {{ (update.downloaded / 1048576).toFixed(1) }} MB<span v-if="update.total"> / {{ (update.total / 1048576).toFixed(1) }} MB</span>
    </p>
    <p v-if="update.build === '便携版'" class="hint">从发布页下载新版 ZIP，保留原来的 data 文件夹。</p>
    <p v-else-if="!update.canInstall" class="hint">开发版仅检查正式版本。发布页的安装版支持自动更新。</p>
    <p v-else-if="update.automatic" class="hint">后台下载新版。退出 BAAA 时，若游戏已关闭，将静默安装。下次启动即为新版。</p>
    <p v-else class="hint">可手动检查新版并选择安装时间。</p>
    <div class="row">
      <button v-if="update.state !== 'disabled'" :disabled="updateBusy" @click="updateAction(commands.checkUpdate)">{{ update.state === 'checking' ? '正在检查…' : '检查更新' }}</button>
      <button v-if="update.version && update.canInstall" class="primary" :disabled="updateBusy || matchActive" @click="updateAction(commands.installUpdate)">{{ update.state === 'ready' ? '立即更新并重启' : '下载并安装' }} {{ update.version }}</button>
      <button @click="updateAction(commands.openReleases)">打开发布页</button>
    </div>
    <p v-if="update.version && matchActive && update.canInstall" class="hint">比赛或回放结束后可立即安装。</p>
    <p v-if="updateError" class="error" role="alert">{{ updateError }}</p>
    <details v-if="update.notes"><summary>版本说明</summary><p class="release-notes">{{ update.notes }}</p></details>
  </section>
  <section class="card" aria-labelledby="sources-heading" :aria-busy="sourcesBusy">
    <h2 id="sources-heading">数据源</h2>
    <p>玩家资料、近期比赛和战报来自 STB。BATrace 提供社区标记、昵称搜索和单位目录。</p>
    <p class="hint">优先复用缓存。服务异常时暂停重试，已保存的资料与战报仍可查看。</p>
    <label class="row">
      <input
        type="checkbox"
        :checked="dataSources.useSystemProxy"
        :disabled="!snapshot || sourcesBusy"
        @change="changeSystemProxy"
      />
      使用系统代理（直连海外数据源超时时开启）
    </label>
    <p class="hint">切换后立即重建连接并清空超时冷却，无需重启软件，可直接点击下方按钮重测。</p>
    <button :disabled="sourcesBusy" @click="checkSources">{{ sourcesBusy ? "正在查询…" : "查询数据源状态" }}</button>
    <p v-if="!sourceChecks && !sourcesBusy" class="hint">尚未查询。手动检查会请求少量公开样本，结果保留 30 秒。</p>
    <p v-if="sourcesBusy" role="status">正在分别检查各接口，通常需要几秒钟…</p>
    <p v-if="sourcesError" class="error" role="alert">{{ sourcesError }}</p>
    <div v-if="sourceChecks" class="source-results" aria-live="polite">
      <div v-for="source in sourceChecks" :key="source.name" class="source-result">
        <strong>{{ source.name }}</strong>
        <span :class="source.available ? 'hint' : 'error'">{{ source.available ? "可用" : "未通过" }} · {{ source.message }}</span>
        <span class="hint num">{{ source.latencyMs }} ms · {{ new Date(source.checkedAt * 1000).toLocaleTimeString() }}</span>
      </div>
      <p class="hint">结果仅代表本机此次样本请求。战报样本可能过期；一个接口可用不代表所有功能正常。</p>
    </div>
  </section>
  <PlayerDisplaySettings />
  <section class="card">
    <h2>随游戏启动与退出</h2>
    <label class="row">
      <input type="checkbox" :checked="gameAutostart" :disabled="autostartBusy" @change="changeAutostart" />
      启动 Broken Arrow 时打开 BAAA
    </label>
    <p class="hint">开启后，Windows 登录时会运行轻量监听程序。游戏期间手动退出 BAAA 后，下次启动游戏时再打开。</p>
    <label class="row">
      <input type="checkbox" :checked="gameLifecycle.exitWithGame" :disabled="!snapshot"
        @change="run(() => saveSetting(gameLifecycle, 'ui.gameLifecycle', { exitWithGame: ($event.target as HTMLInputElement).checked }))" />
      退出 Broken Arrow 时关闭 BAAA
    </label>
    <p v-if="lifecycleError" role="alert" class="error">{{ lifecycleError }}</p>
  </section>
  <section class="card" aria-labelledby="skin-heading">
    <h2 id="skin-heading">外观</h2>
    <div class="skins" role="radiogroup" aria-label="皮肤">
      <!-- 每个选项带自己的 data-skin，按那个皮肤的变量渲染，当作预览；行内样式叠加这个皮肤上改过的颜色 -->
      <label
        v-for="option in skins"
        :key="option.id"
        class="skin-option"
        :data-skin="option.id"
        :style="colorVars(skinSettings.colors[option.id])"
      >
        <span class="skin-preview" aria-hidden="true">
          <span class="sp-nav"><i /><i class="on" /><i /></span>
          <span class="sp-main">
            <span class="sp-card">
              <span class="sp-head"><i class="sp-title" /><b class="sp-value num">12:34</b></span>
              <span class="sp-row self"><i class="sp-friend" /><i class="sp-line" /></span>
              <span class="sp-row"><i class="sp-foe" /><i class="sp-line" /></span>
            </span>
            <span class="sp-button">保存</span>
          </span>
        </span>
        <span class="skin-name">
          <input type="radio" name="skin" :value="option.id" :checked="currentSkin === option.id" @change="chooseSkin(option.id)" />
          {{ option.name }}
        </span>
        <span class="skin-description">{{ option.description }}</span>
      </label>
    </div>
    <p class="hint">主窗口与悬浮窗同时切换。</p>

    <h3>颜色 · {{ currentSkinName }}</h3>
    <p class="hint">只改当前皮肤，换皮肤时各自保留；主窗口与悬浮窗同时生效。</p>
    <div class="grid">
      <template v-for="c in colorRows" :key="c.key">
        <label :for="`color-${c.key}`">{{ c.name }}</label>
        <div class="row">
          <input
            :id="`color-${c.key}`"
            type="color"
            class="swatch"
            :value="c.value"
            @change="setColor(c.key, ($event.target as HTMLInputElement).value)"
          />
          <span class="code">{{ c.value }}</span>
          <span class="hint">{{ c.usage }}</span>
          <button v-if="c.custom" class="small" @click="setColor(c.key, null)">恢复皮肤颜色</button>
          <span v-if="c.low" class="low-contrast">对比度只有 {{ c.low.toFixed(1) }}:1，作文字时可能看不清</span>
        </div>
      </template>
    </div>

    <ReportColorSettings />

    <h3>字号与间距</h3>
    <div class="grid">
      <label for="font-scale">字号</label>
      <div class="row">
        <input
          id="font-scale"
          type="range"
          :min="fontScaleRange.min"
          :max="fontScaleRange.max"
          :step="fontScaleRange.step"
          :value="skinSettings.fontScale"
          @change="setFontScale(($event.target as HTMLInputElement).value)"
        />
        <span class="num">{{ Math.round(skinSettings.fontScale * 100) }}%</span>
      </div>
      <label id="density-label">间距</label>
      <div class="row" role="radiogroup" aria-labelledby="density-label">
        <label v-for="d in densities" :key="d.id" class="check">
          <input type="radio" name="density" :checked="skinSettings.density === d.id" @change="setDensity(d.id)" />
          {{ d.name }}
        </label>
      </div>
    </div>
    <p class="hint">字号与间距只调整主窗口；悬浮窗的大小用下面“悬浮窗”里的缩放。</p>
    <div class="row actions">
      <button :disabled="isDefaultAppearance(skinSettings)" @click="resetAppearance">恢复默认外观</button>
      <span class="hint">恢复「{{ currentSkinName }}」的颜色和默认字号、间距</span>
    </div>
  </section>

  <section id="overlay-layout" class="card" aria-labelledby="overlay-settings-heading">
    <h2 id="overlay-settings-heading">悬浮窗</h2>
    <h3 id="overlay-layout-heading">对局中的布局</h3>
    <div class="layout-choice" role="radiogroup" aria-labelledby="overlay-layout-heading">
      <label class="layout-option" :class="{ chosen: !appearance.coverTopHud }">
        <input type="radio" name="overlay-layout" :checked="!appearance.coverTopHud" @change="run(() => saveSetting(appearance, 'ui.overlay', { coverTopHud: false }))" />
        <svg viewBox="0 0 32 22" aria-hidden="true"><rect x="1" y="1" width="30" height="20" rx="2" /><rect class="fill" x="21" y="3.5" width="8" height="15" rx="1" /></svg>
        <span><b>侧栏</b><small>在可移动的侧栏中显示战况、空军计时和玩家名单，可调整宽度和透明度。</small></span>
      </label>
      <label class="layout-option" :class="{ chosen: appearance.coverTopHud }">
        <input type="radio" name="overlay-layout" :checked="appearance.coverTopHud" @change="run(() => saveSetting(appearance, 'ui.overlay', { coverTopHud: true }))" />
        <svg viewBox="0 0 32 22" aria-hidden="true"><rect x="1" y="1" width="30" height="20" rx="2" /><rect class="fill" x="8" y="1" width="16" height="5" rx="1" /></svg>
        <span><b>顶部计分栏</b><small>用不透明的横条覆盖游戏顶部的计分栏，解锁后可拖动。</small></span>
      </label>
    </div>
    <p class="hint">只在对局进行中、读到游戏计分栏之后生效，开局前和结束后都是侧栏。解锁悬浮窗后，点它右上角的布局按钮也能切换。</p>
    <h3>窗口</h3>
    <div class="grid">
      <label>显示</label>
      <div class="row">
        <button @click="run(() => commands.setOverlayVisible(!status?.overlayVisible), '已切换')">
          {{ status?.overlayVisible ? "隐藏悬浮窗" : "显示悬浮窗" }}
        </button>
      </div>
      <label>锁定</label>
      <div class="row">
        <span :class="status?.overlayLocked ? 'ok' : 'hint'">
          {{ status?.overlayLocked ? "已锁定：鼠标穿透到游戏，只有锁按钮可以点" : "未锁定：可以拖动、点击悬浮窗上的按钮" }}
        </span>
        <button @click="run(() => commands.setOverlayLocked(!status?.overlayLocked), '已切换')">
          {{ status?.overlayLocked ? "解锁" : "锁定" }}
        </button>
      </div>
      <label>吸附边缘</label>
      <label class="check"><input type="checkbox" :checked="appearance.snapEdges" @change="run(() => saveSetting(appearance, 'ui.overlay', { snapEdges: ($event.target as HTMLInputElement).checked }))" />拖动松手后靠近屏幕边缘时贴边，展开收起时保持贴边</label>
      <label for="overlay-air-prediction">空军预测</label>
      <label class="check">
        <input id="overlay-air-prediction" type="checkbox" :checked="appearance.airPredictionEnabled" @change="run(() => saveSetting(appearance, 'ui.overlay', { airPredictionEnabled: ($event.target as HTMLInputElement).checked }))" />
        预测双方战机冷却，提示己方战机就绪、敌方常用机型和可能携带的核弹
      </label>
    </div>
    <h3>尺寸与外观</h3>
    <div class="grid">
      <label for="overlay-width">窗口宽度</label>
      <div class="row"><input id="overlay-width" type="number" min="280" max="720" :value="appearance.width" @change="changeWidth" /><span class="hint">px</span></div>
      <template v-for="slider in overlaySliders" :key="slider.key">
        <label :for="`overlay-${slider.key}`">{{ slider.label }}</label>
        <div class="row">
          <input
            :id="`overlay-${slider.key}`"
            type="range"
            :min="slider.min"
            :max="slider.max"
            :step="slider.step"
            :value="Math.round(appearance[slider.key] * 100)"
            :aria-valuetext="`${Math.round(appearance[slider.key] * 100)}%`"
            @change="run(() => saveSetting(appearance, 'ui.overlay', { [slider.key]: ($event.target as HTMLInputElement).valueAsNumber / 100 }))"
          />
          <span class="num">{{ Math.round(appearance[slider.key] * 100) }}%</span>
          <span v-if="slider.key === 'fadePosition'" class="hint">从左边缘量起，起点右侧保持背景不透明度</span>
          <span v-if="slider.key === 'fadeEndOpacity'" class="hint">左边缘保留的背景不透明度比例</span>
        </div>
      </template>
    </div>
    <h3>展开与收起</h3>
    <div class="grid">
      <label>自动展开</label>
      <label class="check"><input type="checkbox" :checked="appearance.autoExpand" @change="run(() => saveSetting(appearance, 'ui.overlay', { autoExpand: ($event.target as HTMLInputElement).checked }))" />随比赛阶段展开与收起</label>
      <label for="collapse-before">准备剩余秒数</label>
      <div class="row"><input id="collapse-before" type="number" min="0" max="180" :disabled="!appearance.autoExpand" :value="appearance.collapseBeforeBattleSecs" @change="run(() => saveSetting(appearance, 'ui.overlay', { collapseBeforeBattleSecs: Math.max(0, Math.min(180, Number(($event.target as HTMLInputElement).value))) }))" /><span class="hint">默认 60 秒时收起</span></div>
      <label>赛后展示</label>
      <span class="hint">日志出现玩家时展开，正式名单到达后保留 10 秒阅读时间，最迟在开战时收起。比赛结束时展示加分，退出房间时收起。</span>
      <label>动效</label>
      <label class="check"><input type="checkbox" :checked="appearance.animations" @change="run(() => saveSetting(appearance, 'ui.overlay', { animations: ($event.target as HTMLInputElement).checked }))" />展开过渡、均分计数与加分动效</label>
    </div>
    <h3>提醒</h3>
    <div class="grid">
      <label>提醒时</label>
      <div class="row">
        <label class="check">
          <input
            type="checkbox"
            :checked="alerts.sound"
            @change="run(() => saveSetting(alerts, 'ui.alerts', { sound: ($event.target as HTMLInputElement).checked }))"
          />
          响铃
        </label>
        <label class="check">
          <input
            type="checkbox"
            :checked="alerts.showOverlay"
            @change="run(() => saveSetting(alerts, 'ui.alerts', { showOverlay: ($event.target as HTMLInputElement).checked }))"
          />
          显示被隐藏的悬浮窗
        </label>
      </div>
    </div>
  </section>

  <section id="compliance-card" class="card">
    <h2>安全合规分层（L0 / L1 / L2）</h2>
    <p class="hint">
      BAAA 绝不读取/写入游戏内存，绝不注入按键或鼠标操作，仅使用只读日志、内置目录与系统标准截图接口。以下按敏感度显式分层控制：
    </p>
    <div class="grid">
      <label>L0 离线工具（零风险）</label>
      <label class="check">
        <input
          type="checkbox"
          :checked="compliance.l0OfflineTools"
          @change="run(() => saveSetting(compliance, 'ui.compliance', { l0OfflineTools: ($event.target as HTMLInputElement).checked }))"
        />
        1.3.0 兵种目录/互见计算、22 张地形部署简报、本地日志/卡组体检、赛后复盘（默认开启，零画面捕获）
      </label>

      <label>L1 己方 HUD 战场副官</label>
      <div class="col">
        <label class="check">
          <input
            type="checkbox"
            :checked="compliance.l1OwnHudAdjutant"
            @change="run(() => saveSetting(compliance, 'ui.compliance', { l1OwnHudAdjutant: ($event.target as HTMLInputElement).checked }))"
          />
          开启单行战场副官（默认关闭；免责说明：仅读取己方顶栏计分与右下角己方在场战机油量/返航状态，绝不扫描敌方）
        </label>
        <div class="row">
          <label class="check">
            <input
              type="checkbox"
              :disabled="!compliance.l1OwnHudAdjutant"
              :checked="compliance.l1SoundEnabled"
              @change="run(() => saveSetting(compliance, 'ui.compliance', { l1SoundEnabled: ($event.target as HTMLInputElement).checked }))"
            />
            分级短提示音
          </label>
          <label class="check">
            <input
              type="checkbox"
              :disabled="!compliance.l1OwnHudAdjutant"
              :checked="compliance.l1VoiceEnabled"
              @change="run(() => saveSetting(compliance, 'ui.compliance', { l1VoiceEnabled: ($event.target as HTMLInputElement).checked }))"
            />
            紧急语音播报（仅低油返航/突发重损）
          </label>
        </div>
      </div>

      <label for="ar-ground-overlay">地面 AR 点位</label>
      <label class="check">
        <input
          id="ar-ground-overlay"
          type="checkbox"
          :checked="compliance.arGroundOverlay"
          @change="run(() => saveSetting(compliance, 'ui.compliance', { arGroundOverlay: ($event.target as HTMLInputElement).checked }))"
        />
        我确认仅在离线训练或游戏内回放中使用实验地面标记。启用后按 {{ AR_TOGGLE_HOTKEY }} 显示或隐藏。
      </label>
      <label for="ar-opacity">地面 AR 不透明度</label>
      <div class="row">
        <input
          id="ar-opacity"
          type="range"
          min="40"
          max="100"
          step="1"
          :disabled="!compliance.arGroundOverlay"
          :value="Math.round(appearance.arOpacity * 100)"
          @change="run(() => saveSetting(appearance, 'ui.overlay', { arOpacity: ($event.target as HTMLInputElement).valueAsNumber / 100 }))"
        />
        <span class="num">{{ Math.round(appearance.arOpacity * 100) }}%</span>
      </div>
      <label>L2 敌方标记像素扫描</label>
      <div class="col">
        <label class="check">
          <input
            type="checkbox"
            :checked="compliance.l2EnemyMarkerScan"
            @change="run(() => saveSetting(compliance, 'ui.compliance', { l2EnemyMarkerScan: ($event.target as HTMLInputElement).checked }))"
          />
          启用敌机红标视觉扫描（默认关闭；未开启时底层绝不运行敌方画面扫描）
        </label>
        <span class="low-contrast">
          ⚠ 联机强警示：此项属于屏幕敌方目标识别，虽不碰游戏内存，但在联机排位中仍可能触及第三方辅助灰色边界；建议仅在单机测试使用，开启风险由使用者自担。
        </span>
      </div>
    </div>
  </section>

  <section id="byok-card" class="card">
    <h2>首波出兵单 BYOK 顾问（可选，默认关闭）</h2>
    <p class="hint">
      关闭时「体检 &amp; 首波出兵」100% 走本地规则引擎（离线零延迟）。如需接入自有大模型（Gemini / OpenAI 兼容 / 本地 Ollama）结合地图锚点细化首波方案，可在此填写配置。所有模型输出均经 Rust 端 .dek 白名单、份数上限与预算硬校验，0 幻觉。
    </p>
    <div class="grid">
      <label>启用 BYOK 顾问</label>
      <label class="check">
        <input
          type="checkbox"
          :checked="byokAdvisor.enabled"
          @change="run(() => saveSetting(byokAdvisor, 'ui.byokAdvisor', { enabled: ($event.target as HTMLInputElement).checked }))"
        />
        生成首波出兵单时调用下方自带模型接口（密钥仅保存于本机配置）
      </label>
      <label for="byok-provider">接口协议</label>
      <select id="byok-provider" v-model="byokProvider" @change="onByokProviderChange">
        <option value="openai">OpenAI 兼容（OpenAI / DeepSeek / OpenRouter / vLLM）</option>
        <option value="gemini">Google Gemini（generateContent）</option>
        <option value="ollama">本地 Ollama（/api/chat，无需 Key）</option>
      </select>
      <label for="byok-url">Base URL</label>
      <input id="byok-url" v-model="byokBaseUrl" type="text" placeholder="https://api.openai.com/v1" />
      <label for="byok-model">模型名称</label>
      <input id="byok-model" v-model="byokModel" type="text" placeholder="gpt-4o-mini / gemini-2.5-flash / qwen2.5:7b" />
      <label for="byok-key">API Key</label>
      <input id="byok-key" v-model="byokApiKey" type="password" autocomplete="off" :placeholder="byokProvider === 'ollama' ? '本地 Ollama 可留空' : '仅保存在本机配置文件'" />
    </div>
    <div class="row actions">
      <button class="primary" type="button" @click="saveByokConfig">保存 BYOK 配置</button>
    </div>
  </section>

  <section id="hotkeys-card" class="card">
    <h2>快捷键</h2>
    <p class="hint">点击输入框后直接按下组合键即可录制（支持 Ctrl/Alt/Shift + 字母/数字/F1-F12）；按 Backspace 清空以禁用。</p>
    <div class="grid">
      <label>显示 / 隐藏悬浮窗</label>
      <input
        v-model="toggleOverlayKey"
        type="text"
        :placeholder="recordingSlot === 'toggleOverlay' ? '请按下组合键…' : '留空禁用'"
        @focus="recordingSlot = 'toggleOverlay'"
        @blur="recordingSlot = null"
        @keydown.prevent="captureHotkey($event, 'toggleOverlay')"
      />
      <label>锁定 / 解锁悬浮窗</label>
      <input
        v-model="toggleLockKey"
        type="text"
        :placeholder="recordingSlot === 'toggleLock' ? '请按下组合键…' : '留空禁用'"
        @focus="recordingSlot = 'toggleLock'"
        @blur="recordingSlot = null"
        @keydown.prevent="captureHotkey($event, 'toggleLock')"
      />
      <label>兵种光学 / 互见速查</label>
      <input
        v-model="toggleUnitLookupKey"
        type="text"
        :placeholder="recordingSlot === 'toggleUnitLookup' ? '请按下组合键…' : '留空禁用'"
        @focus="recordingSlot = 'toggleUnitLookup'"
        @blur="recordingSlot = null"
        @keydown.prevent="captureHotkey($event, 'toggleUnitLookup')"
      />
      <label>地图点位与地形速查</label>
      <input
        v-model="toggleMapBriefKey"
        type="text"
        :placeholder="recordingSlot === 'toggleMapBrief' ? '请按下组合键…' : '留空禁用'"
        @focus="recordingSlot = 'toggleMapBrief'"
        @blur="recordingSlot = null"
        @keydown.prevent="captureHotkey($event, 'toggleMapBrief')"
      />
      <label>防空雷达反辐射节拍器</label>
      <input
        v-model="triggerRadarPacerKey"
        type="text"
        :placeholder="recordingSlot === 'triggerRadarPacer' ? '请按下组合键…' : '留空禁用'"
        @focus="recordingSlot = 'triggerRadarPacer'"
        @blur="recordingSlot = null"
        @keydown.prevent="captureHotkey($event, 'triggerRadarPacer')"
      />
      <label>显示 / 隐藏地面 AR</label>
      <span>{{ AR_TOGGLE_HOTKEY }}（启用地面 AR 后可用）</span>
    </div>
    <div class="row actions">
      <button class="primary" @click="saveHotkeys">保存快捷键</button>
      <button type="button" @click="resetHotkeys">恢复默认</button>
    </div>
    <p v-for="error in status?.hotkeyErrors ?? []" :key="error" class="error">{{ error }}</p>
  </section>

  <RadarBaselineSettings />


  <section class="card">
    <h2>游戏日志</h2>
    <LogDirectory settings />
  </section>

  <section class="card">
    <h2>诊断</h2>
    <p class="hint">
      BAAA 把运行过程记在诊断日志里，出问题时用来排查。日志里有玩家 ID，需要发给别人时请用“导出诊断包”：
      导出时玩家 ID、比赛 ID 和 Windows 用户名会被替换，不包含玩家名字。
    </p>
    <div class="grid">
      <label>位置</label>
      <div class="row">
        <span class="path">{{ status?.diagDir || "未写入" }}</span>
        <button :disabled="!status?.diagDir" @click="run(() => commands.openDiagDir(), '已打开')">打开目录</button>
      </div>
      <label id="diag-level-label">记录档位</label>
      <div class="row" role="radiogroup" aria-labelledby="diag-level-label">
        <label v-for="option in diagLevels" :key="option.level" class="check">
          <input type="radio" name="diag-level"
            :checked="!status?.diagLockedBy && diag.level === option.level"
            :disabled="!status || !snapshot || !!status.diagLockedBy"
            @change="setDiagLevel(option.level)" />
          {{ option.label }}
        </label>
      </div>
    </div>
    <p v-if="status?.diagLockedBy" class="hint">当前档位由{{ status.diagLockedBy }}决定。</p>
    <p v-if="status?.diagError" class="error">{{ status.diagError }}</p>
    <div class="row actions">
      <button class="primary" :disabled="!status?.diagDir" @click="exportDiag">导出诊断包</button>
    </div>
  </section>

  <section class="card">
    <h2>数据</h2>
    <p class="hint">长期数据保存在 {{ status?.dataDir ?? "…" }}</p>
  </section>

  <div v-if="message" class="toast">
    <span role="status" :class="message.ok ? 'ok' : 'error'">{{ message.text }}</span>
    <button aria-label="关闭反馈" @click="message = null">关闭</button>
  </div>
</template>

<style scoped>
.source-results { margin-top: 1rem; }
.source-result { display: grid; grid-template-columns: minmax(10rem, 1fr) minmax(0, 2fr); gap: .35rem 1rem; padding: .75rem 0; border-bottom: 1px solid var(--bax-border); overflow-wrap: anywhere; }
.source-result > :last-child { grid-column: 2; }
@media (max-width: 640px) {
  .source-result { grid-template-columns: minmax(0, 1fr); }
  .source-result > :last-child { grid-column: 1; }
}

.skins { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 12px; margin-bottom: 8px; }
.skin-option { display: flex; flex-direction: column; gap: 6px; min-width: 0; padding: 10px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius); background: var(--bax-app-bg); color: var(--bax-fg); font-family: var(--bax-font); cursor: pointer; }
.skin-option:hover { border-color: color-mix(in srgb, var(--bax-accent) 50%, var(--bax-border)); }
.skin-option:has(input:checked) { border-color: var(--bax-accent); box-shadow: inset 0 0 0 1px var(--bax-accent); }
.skin-option:has(input:focus-visible) { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.skin-option input { margin: 0; accent-color: var(--bax-accent); }
.skin-name { display: flex; align-items: center; gap: 6px; font-weight: 600; }
.skin-description { color: var(--bax-muted); font-size: calc(12px * var(--bax-font-scale)); }
.skin-preview { display: grid; grid-template-columns: 28% minmax(0, 1fr); height: 96px; margin-bottom: 4px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); overflow: hidden; }
.skin-preview i { display: block; }
.sp-nav { display: flex; flex-direction: column; gap: 6px; padding: 10px 6px; background: var(--bax-nav-bg); border-right: 1px solid var(--bax-border); }
.sp-nav i { height: 6px; border-radius: min(2px, var(--bax-radius-xs)); background: var(--bax-faint); }
.sp-nav i.on { background: var(--bax-muted); box-shadow: -3px 0 0 var(--bax-nav-active-edge); }
.sp-main { display: flex; flex-direction: column; gap: 6px; padding: 8px; }
.sp-card { display: flex; flex-direction: column; gap: 4px; padding: 6px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-xs); background: var(--bax-surface); }
.sp-head { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.sp-title { width: 40%; height: 5px; background: var(--bax-muted); box-shadow: calc(-1 * var(--bax-heading-mark)) 0 0 var(--bax-heading-mark-color); }
.sp-value { color: var(--bax-value); font-size: 13px; line-height: 1; /* 固定尺寸框，字号不缩放 */ }
.sp-row { display: flex; align-items: center; gap: 6px; padding: 2px 4px; background: transparent; }
.sp-row.self { background: var(--bax-self-bg); box-shadow: inset 2px 0 0 var(--bax-self-edge); }
.sp-friend, .sp-foe { width: 18px; height: 5px; border-radius: min(2px, var(--bax-radius-xs)); background: var(--bax-friend); }
.sp-foe { background: var(--bax-foe); }
.sp-line { flex: 1; height: 4px; background: var(--bax-faint); }
.sp-button { align-self: flex-end; padding: 1px 8px; border-radius: var(--bax-radius-xs); background: var(--bax-accent); color: var(--bax-on-accent); font-size: 10px; font-weight: 600; /* 固定尺寸框，字号不缩放 */ }
.swatch { width: 40px; height: 26px; padding: 0; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-xs); background: var(--bax-surface-2); cursor: pointer; }
.swatch::-webkit-color-swatch-wrapper { padding: 3px; }
.swatch::-webkit-color-swatch { border: 0; border-radius: min(2px, var(--bax-radius-xs)); }
.swatch:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.code { min-width: 4.5em; font-family: var(--bax-mono); font-size: calc(12px * var(--bax-font-scale)); }
button.small { padding: 2px 8px; font-size: calc(12px * var(--bax-font-scale)); }
.low-contrast { flex-basis: 100%; color: var(--bax-warn); font-size: calc(12px * var(--bax-font-scale)); }
.release-notes { white-space: pre-wrap; overflow-wrap: anywhere; }
input[type="number"] { width: 72px; padding: 5px 8px; border: 1px solid var(--bax-border); border-radius: var(--bax-radius-sm); background: var(--bax-surface-2); color: var(--bax-fg); }
input[type="number"]:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.card + .card {
  margin-top: calc(16px * var(--bax-density));
}

.grid {
  display: grid;
  grid-template-columns: calc(150px * var(--bax-font-scale)) minmax(0, 1fr);
  gap: calc(10px * var(--bax-density)) 16px;
  align-items: center;
}

.grid > label {
  color: var(--bax-muted);
  font-size: calc(13px * var(--bax-font-scale));
}

.layout-choice {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(calc(240px * var(--bax-font-scale)), 1fr));
  gap: 10px;
}

.layout-option {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-sm);
  cursor: pointer;
}

.layout-option.chosen {
  border-color: var(--bax-accent);
  background: var(--bax-selected-bg);
}

.layout-option svg {
  flex: none;
  width: 44px;
  fill: none;
  stroke: var(--bax-muted);
  stroke-width: 1.5;
}

.layout-option svg .fill {
  fill: var(--bax-muted);
  stroke: none;
}

.layout-option.chosen svg {
  stroke: var(--bax-accent-text);
}

.layout-option.chosen svg .fill {
  fill: var(--bax-accent-text);
}

.layout-option b,
.layout-option small {
  display: block;
}

.layout-option small {
  color: var(--bax-muted);
}

.check {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-right: 12px;
}

.col {
  display: grid;
  gap: 6px;
}

.actions {
  margin-top: 12px;
}

.toast {
  position: fixed;
  bottom: 12px;
  right: 16px;
  z-index: 2;
  display: flex;
  align-items: center;
  gap: 12px;
  max-width: min(38em, 80vw);
  padding: 8px 12px;
  overflow-wrap: anywhere;
  background: var(--bax-surface-2);
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-sm);
}

.path {
  font-family: var(--bax-mono);
  font-size: calc(12px * var(--bax-font-scale));
  word-break: break-all;
}
</style>
