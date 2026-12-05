<script setup lang="ts">
import { computed, ref, watch } from "vue";
import type { UnitClass } from "../shared/bindings/UnitClass";
import { unitIconFile } from "./unit-icon";
import UnitGlyph from "./UnitGlyph.vue";

const props = defineProps<{ id: number; name: string; kind: UnitClass; unitOnly?: boolean; thumbnail?: string | null }>();
const baseUrl = import.meta.env.BASE_URL;
const file = computed(() => props.thumbnail ?? unitIconFile(props.id, props.name));
const failed = ref(false);
watch(file, () => { failed.value = false; });
</script>
<template>
  <img v-if="file && !failed" :src="`${baseUrl}unit-icons/${encodeURIComponent(file)}`" alt="" class="unit-icon" :class="{ white: unitOnly }" loading="lazy" @error="failed = true" />
  <span v-else-if="unitOnly" class="missing-unit" :title="`${name}：暂无单位图标`">{{ name }}</span>
  <UnitGlyph v-else :kind="kind" />
</template>
<style scoped>
.unit-icon { width: 48px; height: 26px; object-fit: contain; flex-shrink: 0; filter: var(--bax-icon-filter); }
.white { filter: var(--bax-glyph-filter); }
.missing-unit { display: block; width: 44px; color: var(--bax-glyph); font-size: 11px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; /* 固定尺寸框，字号不缩放 */ }
</style>
