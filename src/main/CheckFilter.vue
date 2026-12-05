<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
const props = defineProps<{ label: string; allowSolo?: boolean; options: { value: string | number; label: string; group?: string; color?: string }[] }>();
const selected = defineModel<(string | number)[]>({ required: true });
const root = ref<HTMLDetailsElement | null>(null);
const checkedOptions = computed(() => props.options.filter(option => selected.value.includes(option.value)));
const summary = computed(() => {
  const count = checkedOptions.value.length;
  if (!count) return "未选择";
  if (count === props.options.length) return "全部";
  if (props.allowSolo && count <= 2) return checkedOptions.value.map(option => option.label).join("、");
  return count + "/" + props.options.length;
});
function setAll(checked: boolean) {
  const available = new Set(props.options.map(o => o.value));
  selected.value = [...selected.value.filter(value => !available.has(value)), ...(checked ? [...available] : [])];
}
function close(event: PointerEvent) { if (root.value && !root.value.contains(event.target as Node)) root.value.open = false; }
function escape(event: KeyboardEvent) {
  if (event.key === "Escape" && root.value?.open) {
    root.value.open = false; root.value.querySelector("summary")?.focus();
  }
}
onMounted(() => document.addEventListener("pointerdown", close));
onBeforeUnmount(() => document.removeEventListener("pointerdown", close));
</script>

<template>
  <details ref="root" class="check-filter" @keydown="escape">
    <summary class="dropdown-trigger">{{ label }} <span :title="summary">{{ summary }}</span></summary>
    <div class="check-options" :aria-label="label">
      <div class="actions"><button type="button" @click="setAll(true)">全选</button><button type="button" @click="setAll(false)">清空</button></div>
      <template v-for="(option, index) in options" :key="option.value">
        <strong v-if="option.group && option.group !== options[index - 1]?.group" class="group-name">{{ option.group }}</strong>
        <div class="option">
          <label><input v-model="selected" type="checkbox" :value="option.value" /><i v-if="option.color" class="swatch" :style="{background:option.color}" aria-hidden="true" />{{ option.label }}</label>
          <button v-if="allowSolo" type="button" :aria-label="'只选 '+option.label" @click="selected = [option.value]">只选</button>
        </div>
      </template>
      <p v-if="!options.length">没有可选{{ label }}</p>
    </div>
  </details>
</template>

<style scoped>
.check-filter { position: relative; font-size: calc(12px * var(--bax-font-scale)); color: var(--bax-fg); }
summary { display: flex; align-items: center; list-style: none; cursor: pointer; min-height: 32px; padding: 6px 10px; border: 1px solid var(--bax-faint); border-radius: var(--bax-radius-xs); background: var(--bax-surface-2); }
summary::-webkit-details-marker { display: none; }
summary span { max-width:18ch; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; color: var(--bax-muted); margin-left: 8px; }
summary:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; }
.check-options { position: absolute; top: calc(100% + 4px); left: 0; z-index: 8; min-width: 220px; max-width: min(320px, 75vw); max-height: 280px; overflow: auto; padding: 8px; border: 1px solid var(--bax-faint); border-radius: var(--bax-radius-xs); background: var(--bax-surface-2); }
.group-name { display:block; padding:8px 4px 2px; color:var(--bax-muted); }
.option { display:flex; align-items:center; gap:8px; }
.option label { flex:1; }
.option button { padding:2px 6px; min-height:24px; font-size:inherit; }
.check-options label { display: flex; align-items: center; gap: 8px; padding: 6px 4px; overflow-wrap: anywhere; cursor: pointer; }
.check-options label:hover { background: var(--bax-surface); }
input,.swatch { flex: none; }.swatch { width:8px; height:8px; border-radius:50%; }
.actions { display: flex; gap: 8px; padding-bottom: 6px; border-bottom: 1px solid var(--bax-border); }
.actions button { padding: 3px 10px; font-size: calc(12px * var(--bax-font-scale)); }
</style>
