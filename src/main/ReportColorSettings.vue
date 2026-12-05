<script setup lang="ts">
import { computed, ref } from "vue";
import { commands, errorText, useSnapshot } from "../shared/engine";
import { allySlots, enemySlots, type PlayerColorSlot } from "../shared/report-player-colors";
import { useReportPalette } from "./report-chart";

const { settings, customEnabled, palette } = useReportPalette();
const snapshot = useSnapshot();
const hasOverrides = computed(() => Object.keys(palette.value).some(slot => slot in settings.value));
const groups = [
  { name: "本方", slots: ["self", ...allySlots] as const },
  { name: "敌方", slots: enemySlots },
];
function label(slot: PlayerColorSlot) {
  return slot === "self" ? "本机玩家" : (slot.startsWith("ally") ? "队友 " : "敌方 ") + slot.slice(-1);
}
const saving = ref(false);
const failure = ref("");
async function save(values: typeof settings.value, rollback?: () => void) {
  if (saving.value) return;
  saving.value = true;
  try {
    await commands.setUiSetting("ui.reportPlayerColors", values);
    failure.value = "";
  } catch (e) {
    failure.value = errorText(e);
    rollback?.();
  } finally { saving.value = false; }
}
function toggleCustom(event: Event) {
  const input = event.target as HTMLInputElement;
  return save({ ...settings.value, enabled: input.checked }, () => { input.checked = customEnabled.value; });
}
function changeColor(slot: PlayerColorSlot, event: Event) {
  const input = event.target as HTMLInputElement;
  return save({ ...settings.value, [slot]: input.value }, () => { input.value = palette.value[slot]; });
}
</script>
<template>
  <section aria-labelledby="report-player-colors">
    <h3 id="report-player-colors">比赛记录玩家配色</h3>
    <label class="toggle"><input type="checkbox" :checked="customEnabled" :disabled="saving || !snapshot" @change="toggleCustom" />自定义配色</label>
    <p v-if="!customEnabled" class="hint">使用当前皮肤的 Alpha 和 Bravo 队伍颜色。</p>
    <template v-else>
      <p class="hint">每队按玩家 ID 顺序分配颜色。本机未参战时，以当前查看的玩家所在队为本方，无玩家视角时以 Alpha 为本方。</p>
      <div class="palette">
        <fieldset v-for="group in groups" :key="group.name" :disabled="saving">
          <legend>{{ group.name }}</legend>
          <label v-for="slot in group.slots" :key="slot">{{ label(slot) }}
            <input type="color" :aria-label="label(slot)+'颜色'" :value="palette[slot]" @change="changeColor(slot, $event)" />
          </label>
        </fieldset>
      </div>
      <button type="button" :disabled="saving || !hasOverrides" @click="save({ enabled: true })">恢复默认配色</button>
    </template>
    <p v-if="failure" class="error" role="alert">{{ failure }}</p>
  </section>
</template>
<style scoped>
.palette,label { display:flex; align-items:center; }
.toggle { gap:6px; }
.palette + button { margin-top:8px; }
.palette { align-items:flex-start; gap:clamp(16px,4vw,48px); flex-wrap:wrap; }
fieldset { flex:1 1 180px; max-width:300px; border:0; padding:0; margin:0; min-width:0; }
legend { color:var(--bax-soft); margin-bottom:4px; }
fieldset label { justify-content:space-between; gap:12px; padding:3px 0; border-top:1px solid var(--bax-divider); }
input[type=color] { cursor:pointer; width:62px; height:28px; padding:2px; background:var(--bax-surface-2); border:1px solid var(--bax-faint); border-radius:var(--bax-radius-xs); }
</style>
