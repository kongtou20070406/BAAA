<script setup lang="ts">
import { onBeforeUnmount, ref, useId, watch } from "vue";
import { commands, errorText, useSnapshot } from "../shared/engine";

const props = defineProps<{ matchId: number | null; playerPreview?: boolean; cancelled?: boolean }>();
const panelId = useId();
const expanded = ref(false);
const snapshot = useSnapshot();
const busy = ref("");
const message = ref<{ text: string; error?: boolean; matchId?: number } | null>(null);
let selectionRevision = 0;
watch(() => props.matchId, () => { selectionRevision++; }, { flush: "sync" });
onBeforeUnmount(() => { selectionRevision++; });

async function chooseLog() {
  if (busy.value) return;
  busy.value = "正在选择文件…";
  try {
    const [file] = await commands.pickLogFiles(false);
    if (!file) return;
    busy.value = "正在切换日志…";
    await commands.setLogFile(file);
    message.value = { text: `已选择监听文件：${file}` };
  } catch (error) {
    message.value = { error: true, text: errorText(error) };
  } finally {
    busy.value = "";
  }
}

async function importLogs(pick: boolean) {
  if (busy.value) return;
  busy.value = pick ? "正在选择文件…" : "正在导入…";
  try {
    const files = pick ? await commands.pickLogFiles(true) : undefined;
    if (files && !files.length) return;
    busy.value = "正在导入…";
    const summary = await commands.importHistory(files);
    const failed = summary.failed ? `，${summary.failed} 项失败` : "";
    message.value = { text: `读了 ${summary.files} 份日志，记录 ${summary.matches} 场比赛${failed}`, error: !!summary.failed };
  } catch (error) {
    message.value = { error: true, text: errorText(error) };
  } finally {
    busy.value = "";
  }
}

async function reveal() {
  const id = props.matchId;
  if (id == null || busy.value) return;
  const revision = selectionRevision;
  busy.value = `正在定位对局 ${id} 的日志…`;
  try {
    const file = await commands.locateMatchFile(id);
    if (revision !== selectionRevision) return;
    await commands.revealFileLocation(file.path);
    const action = file.kind === "gameLog" ? "已定位游戏日志" : "本机未找到对应日志，已定位战报 JSON";
    message.value = { matchId: id, text: `${action}：${file.path}` };
  } catch (error) {
    message.value = { matchId: id, error: true, text: errorText(error) };
  } finally {
    busy.value = "";
  }
}

async function openReport() {
  const id = props.matchId;
  if (id == null || props.cancelled || busy.value) return;
  busy.value = "正在准备战报文件…";
  try {
    const path = await commands.openMatchReportFile(id);
    message.value = { matchId: id, text: `战报已保存并打开：${path}` };
  } catch (error) {
    message.value = { matchId: id, error: true, text: errorText(error) };
  } finally {
    busy.value = "";
  }
}
</script>

<template>
  <button v-if="playerPreview" type="button" class="trigger" :disabled="!!busy || cancelled" @click="openReport">下载并打开战报</button>
  <button v-else type="button" class="trigger" :aria-expanded="expanded" :aria-controls="panelId" @click="expanded = !expanded">
    日志 <span aria-hidden="true">{{ expanded ? '▴' : '▾' }}</span>
  </button>
  <div v-show="expanded || playerPreview" :id="panelId" class="toolbar" :class="{ preview: playerPreview }">
    <div v-if="!playerPreview" class="row">
      <button :disabled="!!busy" title="选择一个 .log 文件并持续监听" @click="chooseLog">选择监听日志…</button>
      <button :disabled="!!busy" title="选择一份或多份历史日志导入比赛记录" @click="importLogs(true)">导入日志文件…</button>
      <button :disabled="!!busy || !snapshot?.log.dir" @click="importLogs(false)">导入目录内全部日志</button>
      <button :disabled="!!busy || matchId == null"
        title="在资源管理器中选中本场日志。原件缺失时尝试获取战报 JSON。" @click="reveal">打开本场日志位置</button>
      <button v-if="matchId != null && !cancelled" :disabled="!!busy" @click="openReport">下载并打开战报</button>
    </div>
    <p v-if="busy" class="hint" role="status">{{ busy }}</p>
    <p v-else-if="message && (message.matchId == null || message.matchId === matchId)" role="status"
      :class="message.error ? 'error' : 'hint'">{{ message.text }}</p>
  </div>
</template>

<style scoped>
.trigger { margin-inline-start: auto; }
.toolbar { flex: 0 0 100%; min-width: 0; padding: 8px 0; border-block: 1px solid var(--bax-divider); }
.toolbar.preview { border: 0; padding: 0; }
.toolbar.preview:empty { display: none; }
p { margin: 6px 0 0; overflow-wrap: anywhere; }
</style>
