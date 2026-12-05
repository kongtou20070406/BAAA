<script setup lang="ts">
import { computed, nextTick, ref } from "vue";

import { useAppStatus, useSnapshot } from "../shared/engine";
import { errorNames } from "../shared/format";
import { logStatus } from "../shared/match-presentation";
import { useSetting } from "../shared/settings";
import { useSkin } from "../shared/skin";
import HistoryPanel from "./HistoryPanel.vue";
import MatchPanel from "./MatchPanel.vue";
import { canGoBack, currentTab as tab, goBack, openTab, tabs, type Tab } from "./navigation";
import PlayersPanel from "./PlayersPanel.vue";
import RemindersPanel from "./RemindersPanel.vue";
import SettingsPanel from "./SettingsPanel.vue";

const snapshot = useSnapshot();
const appStatus = useAppStatus();
const dataSources = useSetting(snapshot, "ui.dataSources");
useSkin(snapshot);
const dismissedVersion = ref<string | null>(null);
const updateVersion = computed(() => {
  const update = appStatus.value?.update;
  return !update?.automatic && update?.state === "available" && update.version !== dismissedVersion.value ? update.version : null;
});
async function openUpdate() {
  dismissedVersion.value = appStatus.value?.update.version ?? null;
  openTab("settings");
  await nextTick();
  document.getElementById("app-update")?.focus();
}
const hotkeyErrors = computed(() => appStatus.value?.hotkeyErrors ?? []);
async function openHotkeys() {
  openTab("settings");
  await nextTick();
  document.getElementById("hotkeys-card")?.scrollIntoView({ behavior: "smooth", block: "center" });
}
const panels = { match: MatchPanel, history: HistoryPanel, players: PlayersPanel, reminders: RemindersPanel, settings: SettingsPanel };
/** 导航与刊头上的页名；英文代号只在皮肤打开刊头时显示 */
const pages: Record<Tab, { title: string; code: string }> = {
  match: { title: "当前对局", code: "LIVE MATCH" },
  history: { title: "比赛记录", code: "MATCH LOG" },
  players: { title: "玩家", code: "PLAYER FILES" },
  reminders: { title: "提醒与计时", code: "TIMERS" },
  settings: { title: "设置", code: "CONFIGURATION" },
};
const pageNumber = computed(() => String(tabs.indexOf(tab.value) + 1).padStart(2, "0"));

const logLine = computed(() => logStatus(snapshot.value?.log).text);

const apiLine = computed(() => {
  const api = snapshot.value?.api;
  if (!api) return "";
  if (api.inFlight + api.queued > 0) return `正在查询 ${api.inFlight + api.queued} 人`;
  if (api.lastError) {
    if (api.lastError.kind === "timeout" && !dataSources.value.useSystemProxy) {
      return "上次查询失败：超时（可在「设置 → 数据源」开启系统代理）";
    }
    return `上次查询失败：${errorNames[api.lastError.kind]}`;
  }
  return "";
});
</script>

<template>
  <div class="shell">
    <nav>
      <div class="brand-row">
        <button type="button" class="back" :disabled="!canGoBack" title="返回上一页" aria-label="返回上一页" @click="goBack">
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="M15 8H1.5m7-7-7 7 7 7" /></svg>
        </button>
        <div class="brand">BAAA</div>
      </div>
      <button v-for="t in tabs" :key="t" :class="{ active: tab === t }" @click="openTab(t)">{{ pages[t].title }}</button>
      <div class="status">
        <button v-if="appStatus?.update?.version && (!appStatus.update.automatic || appStatus.update.state === 'ready')" @click="openUpdate">新版本 {{ appStatus.update.version }}</button>
        <div :class="{ error: snapshot?.log.error }">{{ logLine }}</div>
        <div v-if="apiLine">{{ apiLine }}</div>
        <div v-if="snapshot?.archive.pending">{{ snapshot.archive.pending }} 场在等战报</div>
      </div>
    </nav>
    <main>
      <div class="panel-content">
        <!-- 刊头只是装饰，页名已经在导航里；默认不显示（--bax-masthead） -->
        <header class="masthead" aria-hidden="true">
          <span class="mast-number num">{{ pageNumber }}</span>
          <span class="mast-title">{{ pages[tab].title }}</span>
          <span class="mast-code">{{ pages[tab].code }}</span>
        </header>
        <div v-if="hotkeyErrors.length" class="hotkey-banner" role="alert">
          <span>⚠ {{ hotkeyErrors.length }} 项全局快捷键注册失败：{{ hotkeyErrors[0] }}</span>
          <button type="button" @click="openHotkeys">前往设置修改</button>
        </div>
        <KeepAlive include="PlayersPanel,RemindersPanel">
          <component :is="panels[tab]" />
        </KeepAlive>
      </div>
    </main>
    <aside v-if="updateVersion" class="update-toast" aria-label="应用更新">
      <strong role="status">BAAA {{ updateVersion }} 可更新</strong>
      <button type="button" aria-label="关闭更新提醒" class="dismiss" @click="dismissedVersion = updateVersion">×</button>
      <span class="hint">当前版本 {{ appStatus?.update.currentVersion }}</span>
      <button type="button" class="primary" @click="openUpdate">查看更新</button>
    </aside>
  </div>
</template>

<style scoped>
.update-toast { position: fixed; z-index: 10; right: 16px; bottom: 16px; max-width: calc(100vw - 32px); box-sizing: border-box;
  width: 280px; display: grid; grid-template-columns: 1fr auto; align-items: center; gap: 6px 16px; padding: 12px 16px;
  background: var(--bax-surface); border: 1px solid var(--bax-border); border-left: 3px solid var(--bax-accent);
  border-radius: var(--bax-radius-sm); box-shadow: 0 6px 24px #0005; }
.dismiss { justify-self: end; padding: 0; width: 28px; height: 28px; background: transparent; border: none; color: var(--bax-muted); font-size: calc(20px * var(--bax-font-scale)); }
.shell {
  display: grid;
  grid-template-columns: calc(var(--bax-nav-width) * var(--bax-font-scale)) minmax(0, 1fr);
  height: 100vh;
}

nav {
  /* 导航栏里的文字与控件改用导航栏自己的一套颜色；默认就是全局的那一套，皮肤可以做成深色侧板 */
  --bax-fg: var(--bax-nav-fg);
  --bax-muted: var(--bax-nav-muted);
  --bax-surface-2: var(--bax-nav-surface);
  --bax-border: var(--bax-nav-border);
  --bax-bad: var(--bax-nav-bad);
  display: flex;
  flex-direction: column;
  gap: calc(4px * var(--bax-density));
  padding: calc(16px * var(--bax-density)) 10px;
  background: var(--bax-nav-bg);
  color: var(--bax-fg);
  border-right: 1px solid var(--bax-border);
  box-shadow: var(--bax-nav-shadow);
  counter-reset: bax-nav;
}

.brand-row {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  align-items: center;
  column-gap: 4px;
  padding-bottom: 12px;
  font-size: calc(var(--bax-brand-size) * var(--bax-font-scale));
  font-weight: 700;
  font-stretch: var(--bax-display-stretch);
  line-height: 1;
}
nav .back { display: grid; place-items: center; min-width: 30px; min-height: 30px; padding: 0; font: inherit; color: var(--bax-fg); }
.back svg { display: block; width: .75em; height: .75em; width: 1cap; height: 1cap; }
nav .back:hover:enabled { background: var(--bax-surface-2); }
.brand {
  padding: 0;
  text-box-trim: trim-both;
  text-box-edge: cap alphabetic;
  letter-spacing: var(--bax-brand-spacing);
  color: var(--bax-brand);
}

/* 皮肤可以在 BAX 字样下加一行说明，上沿带一条色带；--bax-brand-caption 为 none 时不生成 */
.brand-row::after {
  content: var(--bax-brand-caption);
  display: block;
  grid-column: 1 / -1;
  margin-top: 8px;
  padding-top: 11px;
  background: var(--bax-brand-ribbon);
  color: var(--bax-muted);
  font-family: var(--bax-mono);
  font-size: calc(9px * var(--bax-font-scale));
  font-weight: 500;
  line-height: 1.5;
  font-stretch: normal;
  letter-spacing: 0.12em;
  white-space: nowrap;
}

nav button {
  text-align: left;
  border: none;
  background: transparent;
  color: var(--bax-muted);
}

/* 导航项前的编号，--bax-nav-index 为 none 时不生成 */
nav > button {
  counter-increment: bax-nav;
}

nav > button::before {
  content: var(--bax-nav-index);
  margin-right: 0.75em;
  font-family: var(--bax-mono);
  font-size: 0.82em;
  letter-spacing: 0.04em;
  color: var(--bax-muted);
}

nav > button.active::before {
  color: var(--bax-nav-active-edge);
}

nav button.active {
  background: var(--bax-nav-active-bg);
  box-shadow: inset var(--bax-nav-active-edge-width) 0 0 var(--bax-nav-active-edge);
  color: var(--bax-fg);
}

.status {
  margin-top: auto;
  padding: 0 8px;
  font-size: calc(12px * var(--bax-font-scale));
  color: var(--bax-muted);
}

main {
  overflow: auto;
}

.panel-content {
  padding: calc(20px * var(--bax-density)) calc(24px * var(--bax-density));
}
.hotkey-banner {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: calc(12px * var(--bax-density));
  padding: 8px 12px;
  border: 1px solid color-mix(in srgb, var(--bax-warn) 55%, transparent);
  border-left: 3px solid var(--bax-warn);
  border-radius: var(--bax-radius-sm);
  background: color-mix(in srgb, var(--bax-warn) 12%, transparent);
  color: var(--bax-fg);
  font-size: calc(12px * var(--bax-font-scale));
}

.masthead {
  display: var(--bax-masthead);
  align-items: baseline;
  gap: calc(14px * var(--bax-density));
  margin: 0 0 calc(18px * var(--bax-density));
  padding-bottom: calc(10px * var(--bax-density));
  border-bottom: 2px solid var(--bax-fg);
}

.mast-number {
  font-size: calc(44px * var(--bax-font-scale));
  font-weight: 800;
  font-stretch: var(--bax-display-stretch);
  line-height: 0.9;
  letter-spacing: -0.02em;
}

.mast-title {
  font-size: calc(22px * var(--bax-font-scale));
  font-weight: 700;
}

.mast-code {
  margin-left: auto;
  color: var(--bax-muted);
  font-family: var(--bax-mono);
  font-size: calc(10px * var(--bax-font-scale));
  font-weight: 500;
  letter-spacing: 0.16em;
  white-space: nowrap;
}

@media (max-width: 650px) {
  .shell { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr); }
  nav { flex-direction: row; align-items: center; flex-wrap: wrap; padding: 8px; border-right: 0; border-bottom: 1px solid var(--bax-border); box-shadow: none; }
  .brand-row { padding: 0; font-size: calc(16px * var(--bax-font-scale)); }
  .brand { padding: 0 4px; }
  .brand-row::after { display: none; }
  nav button { padding: 5px 7px; font-size: calc(12px * var(--bax-font-scale)); }
  nav button.active { box-shadow: inset 0 -2px 0 var(--bax-nav-active-edge); }
  .status { display: none; }
  .panel-content { padding: calc(12px * var(--bax-density)); }
  .mast-number { font-size: calc(30px * var(--bax-font-scale)); }
  .mast-title { font-size: calc(18px * var(--bax-font-scale)); }
  .mast-code { display: none; }
}
</style>
