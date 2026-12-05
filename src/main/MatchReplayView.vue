<script setup lang="ts">
// 比赛记录页里的对局回放：Rust 一侧把本机回放整理成场景（bax-engine replay_scene），这里交给回放查看器播放。
// 查看器和 three.js 较大，由 ReportView 按需加载。观察者跟随战报，回放选项放在画面右上角。
// 界面配色跟随当前皮肤：replay-skin.css 把查看器的 --rv-* 变量接到皮肤上，地图主题由皮肤的 --bax-replay-theme 指定。
import { onBeforeUnmount, onMounted, ref, watch } from "vue";

import { briefingTheme, replayThemes } from "../replay/theme";
import { ReplayViewer, type UnitCard, type ViewerPalette } from "../replay/viewer";
import type { VisionMode } from "../replay/vision-overlay";
import { commands, errorText } from "../shared/engine";
import { appearanceRevision } from "../shared/skin";
import type { ReplaySceneFile } from "../shared/bindings/ReplaySceneFile";
import type { ScenePlayer } from "../shared/bindings/ScenePlayer";
import "./replay-skin.css";

const props = defineProps<{
  matchId: number;
  observer: number | null;
  palette: ViewerPalette;
  initialScene?: ReplaySceneFile | null;
}>();
const emit = defineEmits<{
  roster: [players: ScenePlayer[]];
  sceneLoaded: [scene: ReplaySceneFile];
}>();

const host = ref<HTMLDivElement | null>(null);
const error = ref("");
const selectedSupply = ref<string | null>(null);
const selectedUnit = ref<UnitCard | null>(null);
let viewer: ReplayViewer | null = null;
let loaded = false;
let pendingSeek: { t: number; unitId: number | null; visionTeam?: VisionMode } | null = null;
let revision = 0;
let themeId = "";

function applySeek(t: number, unitId: number | null = null, visionTeam?: VisionMode) {
  if (!viewer || !loaded) {
    pendingSeek = { t, unitId, visionTeam };
    return;
  }
  const targetT = Math.max(0, t - 5);
  viewer.seek(targetT);
  if (visionTeam) viewer.setVisionOverlay(visionTeam);
  if (unitId != null && !viewer.focusUnit(unitId, targetT)) {
    viewer.select(unitId);
  }
}

defineExpose({ seekTo: applySeek });

const skinVar = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

/** 当前皮肤指定的回放地图主题；不认识的 id 用简报台。 */
function skinTheme() {
  const id = skinVar("--bax-replay-theme");
  return replayThemes.find(theme => theme.id === id) ?? briefingTheme;
}

/**
 * 回放地图总是深色。战报配色里的队伍色是为页面调的，浅色皮肤的偏暗，画面上换成皮肤给的同色相亮色
 * （--bax-replay-alpha 等，深色皮肤里两者相同，什么也不换）。自定义的玩家色是用户自己选的，不动。
 */
function onMap(palette: ViewerPalette): ViewerPalette {
  const swap = new Map<string, string>();
  for (const key of ["friend", "foe", "alpha", "bravo"]) {
    const page = skinVar(`--bax-${key}`).toLowerCase(), map = skinVar(`--bax-replay-${key}`).toLowerCase();
    if (page && map && page !== map) swap.set(page, map);
  }
  if (!swap.size) return palette;
  const color = (value: string) => swap.get(value.toLowerCase()) ?? value;
  return {
    ...palette,
    teams: { alpha: color(palette.teams.alpha), bravo: color(palette.teams.bravo) },
    stylesFor: players => new Map([...palette.stylesFor(players)].map(([id, style]) => [id, { ...style, color: color(style.color) }])),
  };
}

async function load() {
  if (!viewer) return;
  const request = ++revision;
  loaded = false;
  error.value = "";
  viewer.clear("正在整理回放…");
  try {
    const cached = props.initialScene && props.initialScene.match === props.matchId ? props.initialScene : null;
    const scene = cached ?? await commands.replayScene(props.matchId);
    if (request !== revision || !viewer) return;
    if (!scene) {
      viewer.clear("本机未找到本场回放。");
      return;
    }
    emit("roster", scene.players);
    if (!cached) emit("sceneLoaded", scene);
    await viewer.load(scene, props.observer);
    if (request !== revision || !viewer) return;
    loaded = true;
    if (pendingSeek) {
      const next = pendingSeek;
      pendingSeek = null;
      applySeek(next.t, next.unitId, next.visionTeam);
    }
  } catch (e) {
    if (request !== revision || !viewer) return;
    error.value = errorText(e);
    viewer.clear("回放无法播放。");
  }
}

onMounted(() => {
  try {
    const theme = skinTheme();
    themeId = theme.id;
    viewer = new ReplayViewer(host.value!, {
      maps: `${import.meta.env.BASE_URL}replay-maps/`,
      palette: onMap(props.palette),
      theme,
      globalKeys: true,
    });
    viewer.onChange = () => {
      selectedSupply.value = viewer?.selectedSupplyText ?? null;
      selectedUnit.value = viewer ? viewer.unitCard(viewer.selected) : null;
    };
    void load();
  } catch (e) {
    host.value?.replaceChildren();
    error.value = errorText(e);
  }
});
onBeforeUnmount(() => {
  revision++;
  viewer?.dispose();
  viewer = null;
});
watch(() => props.matchId, () => void load());
watch(() => props.palette, palette => viewer?.setPalette(onMap(palette)));
watch(() => props.observer, id => { if (id !== null) viewer?.setObserver(id); });
// 换皮肤或个人调整后：地图主题与画面上的队伍色可能变了，画布上的读数（击毁报幕、轨迹图图例）要按新配色重画。
// 战报配色本身也依赖外观，上面的 palette 监听通常会先触发；这里再设一次，setPalette 对相同的颜色不做事
watch(appearanceRevision, () => {
  if (!viewer) return;
  const mapped = onMap(props.palette);
  viewer.setPalette(mapped);
  const theme = skinTheme();
  if (theme.id === themeId) viewer.refreshStyle();
  else {
    themeId = theme.id;
    viewer.setTheme(theme, mapped, true);
  }
});
</script>

<template>
  <div class="match-replay">
    <div ref="host" class="viewer bax-replay" />
    <div v-if="selectedUnit" class="unit-strip" :style="{ '--unit-color': selectedUnit.owner?.color ?? 'var(--bax-accent)' }">
      <strong class="unit-name">{{ selectedUnit.name }}</strong>
      <span class="unit-meta">{{ selectedUnit.kind }} · {{ selectedUnit.playerName }} · {{ selectedUnit.status }}</span>
      <span v-if="selectedUnit.radarState !== 'none'" class="unit-radar" :class="selectedUnit.radarState">
        {{ selectedUnit.radarState === 'on' ? '雷达开' : selectedUnit.radarState === 'off' ? '雷达关' : '雷达(估)' }}
        <template v-if="selectedUnit.radarToggles">({{ selectedUnit.radarToggles }}次切换)</template>
      </span>
      <span v-if="selectedUnit.specs" class="unit-specs num">
        光学 {{ selectedUnit.specs.opticsGround }}/{{ selectedUnit.specs.opticsLowAlt }}/{{ selectedUnit.specs.opticsHighAlt }}m · 隐蔽 {{ selectedUnit.specs.stealth }}×<template v-if="selectedUnit.specs.isAirDefenseRadar"> · 雷达 {{ selectedUnit.specs.radarLowAlt }}/{{ selectedUnit.specs.radarHighAlt }}m</template>
      </span>
    </div>
    <p v-if="selectedSupply" class="hint">{{ selectedSupply }}</p>
    <p v-if="error" class="error" role="alert">{{ error }}</p>
    <p class="hint">左键旋转，中/右键平移，Alt+点击穿透兵牌选 3D 单位；快捷键：空格播放暂停、← → ±5s（,/. ±1s）、[ / ] 倍速、T 切简略/写实、V 视野、R 雷达、M 静音、P 投影、B 兵牌、F 全图、F1 隐显 UI。</p>
  </div>
</template>

<style scoped>
.match-replay { margin-top: 10px; }
.viewer {
  height: clamp(380px, 60vh, 660px);
  border-radius: var(--bax-radius-sm);
  overflow: hidden;
  border: 1px solid var(--bax-border);
}
.unit-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 10px;
  margin-top: 8px;
  padding: 6px 10px;
  background: var(--bax-surface-2);
  border: 1px solid var(--bax-border);
  border-left: 3px solid var(--unit-color);
  border-radius: var(--bax-radius-xs);
  font-size: calc(12px * var(--bax-font-scale));
}
.unit-name { color: var(--bax-fg); }
.unit-meta, .unit-specs { color: var(--bax-soft); }
.unit-radar {
  padding: 1px 6px;
  border-radius: var(--bax-radius-xs);
  font-size: calc(11px * var(--bax-font-scale));
  font-weight: 600;
}
.unit-radar.on { background: color-mix(in srgb, var(--bax-good) 20%, transparent); color: var(--bax-good); }
.unit-radar.off { background: color-mix(in srgb, var(--bax-muted) 18%, transparent); color: var(--bax-muted); }
.unit-radar.assumed_on { background: color-mix(in srgb, var(--bax-warn) 20%, transparent); color: var(--bax-warn); }
.match-replay p { margin: 6px 0 0; }
.match-replay:has(.rv-ui-hidden) .hint,
.match-replay:has(.rv-ui-hidden) .unit-strip { visibility: hidden; }
</style>
