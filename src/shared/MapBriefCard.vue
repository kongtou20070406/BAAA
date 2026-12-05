<script setup lang="ts">
// 地图战术速查卡：读取内置 22 张地图的排位点位布局、高程起伏、点位间距离与显式标注「地图边缘估算下界」的各兵种到点 ETA。
import { computed, onMounted, ref, watch } from "vue";

import {
  fetchMapIndex,
  formatEta,
  loadMapBrief,
  matchMapIndexEntry,
  type MapBrief,
  type MapIndexItem,
} from "./map-brief";
import { errorText } from "./engine";

const props = defineProps<{
  mapName?: string | null;
  compact?: boolean;
}>();

const mapsBase = `${import.meta.env.BASE_URL}replay-maps`;
const index = ref<MapIndexItem[]>([]);
const selectedSlug = ref<string>("");
const matchedSlug = ref<string | null>(null);
const manualOverride = ref(false);
const brief = ref<MapBrief | null>(null);
const loading = ref(false);
const failure = ref<string | null>(null);
const isLiveMatchMap = computed(() => matchedSlug.value != null && selectedSlug.value === matchedSlug.value);

async function loadSelected(slug: string) {
  if (!slug) {
    brief.value = null;
    return;
  }
  loading.value = true;
  failure.value = null;
  try {
    brief.value = await loadMapBrief(slug, mapsBase);
  } catch (error) {
    failure.value = errorText(error);
  } finally {
    loading.value = false;
  }
}

function syncFromProp(force = false) {
  if (!index.value.length) return;
  const matched = matchMapIndexEntry(index.value, props.mapName);
  matchedSlug.value = matched?.slug ?? null;
  if (matched && (force || !manualOverride.value)) {
    selectedSlug.value = matched.slug;
  } else if (!selectedSlug.value) {
    selectedSlug.value = index.value[0].slug;
  }
}

function onSelectMap() {
  manualOverride.value = matchedSlug.value != null && selectedSlug.value !== matchedSlug.value;
}

function snapToLiveMap() {
  if (!matchedSlug.value) return;
  manualOverride.value = false;
  selectedSlug.value = matchedSlug.value;
}

onMounted(async () => {
  try {
    index.value = await fetchMapIndex(mapsBase);
    syncFromProp(true);
  } catch (error) {
    failure.value = errorText(error);
  }
});

watch(() => props.mapName, () => {
  manualOverride.value = false;
  syncFromProp(true);
});
watch(selectedSlug, (slug) => {
  void loadSelected(slug);
});
</script>

<template>
  <section class="map-brief" :class="{ compact }">
    <div class="head-row">
      <select v-model="selectedSlug" class="map-select" aria-label="选择地图" @change="onSelectMap">
        <option v-for="m in index" :key="m.slug" :value="m.slug">{{ m.scene }}</option>
      </select>
      <span v-if="isLiveMatchMap" class="mode-pill live">已锁定当前对局</span>
      <span v-else class="mode-pill browse">手动浏览</span>
      <button v-if="matchedSlug && !isLiveMatchMap" type="button" class="snap-btn" @click="snapToLiveMap">回当前图</button>
      <template v-if="brief">
        <span class="meta num">{{ brief.sizeKm[0] }}×{{ brief.sizeKm[1] }} km</span>
        <span class="meta">{{ brief.layoutName }}</span>
        <span v-if="brief.elevationSummary" class="meta num">
          高差 {{ brief.elevationSummary.spanM }}m
        </span>
      </template>
    </div>

    <p v-if="failure" class="error">{{ failure }}</p>
    <p v-else-if="loading" class="hint">正在读取地图点位与地形高程…</p>

    <template v-else-if="brief">
      <div class="disclaimer">{{ brief.etaDisclaimer }}</div>

      <div v-if="brief.elevationSummary" class="elev-strip">
        <span v-if="brief.elevationSummary.highestObjective">制高点：<b>{{ brief.elevationSummary.highestObjective }}</b></span>
        <span v-if="brief.elevationSummary.lowestObjective">低点：<b>{{ brief.elevationSummary.lowestObjective }}</b></span>
      </div>

      <div v-if="compact" class="compact-list">
        <div v-for="o in brief.objectives" :key="o.uid" class="obj-card">
          <div class="obj-card-top">
            <strong>{{ o.name }}</strong>
            <span class="num">
              <template v-if="o.elevationM != null">{{ o.elevationM }}m</template>
              <span class="tag" :class="{ high: o.terrainTag === '高地制高点' || o.terrainTag === '高坡', low: o.terrainTag === '低洼谷地' }">
                {{ o.terrainTag }}
              </span>
            </span>
          </div>
          <div class="obj-card-sub num">
            <span>轮/履 {{ formatEta(o.edgeLowerBound.wheeledSec) }}/{{ formatEta(o.edgeLowerBound.trackedSec) }}</span>
            <span>直/机 {{ formatEta(o.edgeLowerBound.heliSec) }}/{{ formatEta(o.edgeLowerBound.jetSec) }}</span>
            <span v-if="o.nearestNeighbor">邻 {{ o.nearestNeighbor.name }} {{ (o.nearestNeighbor.distM / 1000).toFixed(1) }}km</span>
          </div>
        </div>
      </div>

      <div v-else class="table-wrap">
        <table class="obj-table">
          <thead>
            <tr>
              <th class="left">点位</th>
              <th>高程 / 地形</th>
              <th title="按最近地图边界直线距离与 90 / 65 km/h 估算下界">边缘下界 轮/履</th>
              <th title="按最近地图边界直线距离与 250 / 950 km/h 估算下界">边缘下界 直/机</th>
              <th>最近邻点</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="o in brief.objectives" :key="o.uid">
              <td class="left"><strong>{{ o.name }}</strong></td>
              <td class="num">
                <template v-if="o.elevationM != null">{{ o.elevationM }}m</template>
                <span class="tag" :class="{ high: o.terrainTag === '高地制高点' || o.terrainTag === '高坡', low: o.terrainTag === '低洼谷地' }">
                  {{ o.terrainTag }}
                </span>
              </td>
              <td class="num">{{ formatEta(o.edgeLowerBound.wheeledSec) }} / {{ formatEta(o.edgeLowerBound.trackedSec) }}</td>
              <td class="num">{{ formatEta(o.edgeLowerBound.heliSec) }} / {{ formatEta(o.edgeLowerBound.jetSec) }}</td>
              <td class="num">
                <template v-if="o.nearestNeighbor">
                  {{ o.nearestNeighbor.name }} {{ (o.nearestNeighbor.distM / 1000).toFixed(1) }}km ({{ formatEta(o.nearestNeighbor.wheeledSec) }})
                </template>
                <template v-else>—</template>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div v-if="brief.shortestLinks.length && !compact" class="links-box">
        <span class="links-title">近邻转点走廊（直线距离 / 轮式-履带）</span>
        <div class="link-chips">
          <span v-for="l in brief.shortestLinks" :key="`${l.from}-${l.to}`" class="link-chip num">
            {{ l.from }} ↔ {{ l.to }} · {{ (l.distM / 1000).toFixed(2) }}km · {{ formatEta(l.wheeledSec) }}/{{ formatEta(l.trackedSec) }}
          </span>
        </div>
      </div>
    </template>
  </section>
</template>

<style scoped>
.map-brief { display: grid; gap: 7px; font-size: 12px; color: var(--bax-fg); }
.map-brief.compact { gap: 5px; font-size: 11px; }
.head-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; }
.map-select {
  padding: 4px 8px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-fg);
  font-size: inherit;
}
.meta { color: var(--bax-soft); font-size: 11px; }
.mode-pill {
  padding: 1px 5px;
  border-radius: 3px;
  font-size: 10px;
  font-weight: 600;
}
.mode-pill.live { background: color-mix(in srgb, var(--bax-good) 20%, transparent); color: var(--bax-good); }
.mode-pill.browse { background: var(--bax-surface-2); color: var(--bax-muted); }
.snap-btn {
  padding: 1px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-fg);
  font-size: 10px;
  cursor: pointer;
}
.compact-list { display: grid; gap: 4px; max-height: 185px; overflow-y: auto; }
.obj-card {
  padding: 4px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  display: grid;
  gap: 2px;
}
.obj-card-top { display: flex; justify-content: space-between; align-items: baseline; gap: 6px; }
.obj-card-sub { display: flex; flex-wrap: wrap; gap: 4px 10px; font-size: 10px; color: var(--bax-soft); }
.disclaimer {
  padding: 4px 7px;
  border-radius: var(--bax-radius-xs);
  border-left: 2px solid var(--bax-warn);
  background: color-mix(in srgb, var(--bax-warn) 12%, transparent);
  color: var(--bax-soft);
  font-size: 11px;
}
.elev-strip { display: flex; flex-wrap: wrap; gap: 6px 14px; font-size: 11px; color: var(--bax-soft); }
.elev-strip b { color: var(--bax-fg); }
.table-wrap { overflow-x: auto; max-height: 220px; overflow-y: auto; }
.map-brief.compact .table-wrap { max-height: 175px; }
.obj-table { width: 100%; border-collapse: collapse; }
.obj-table th, .obj-table td {
  padding: 4px 6px;
  border-bottom: 1px solid var(--bax-border);
  text-align: right;
  white-space: nowrap;
}
.obj-table th.left, .obj-table td.left { text-align: left; }
.obj-table th { color: var(--bax-muted); font-weight: 500; font-size: 11px; }
.tag {
  margin-left: 4px;
  padding: 0 4px;
  border-radius: 3px;
  font-size: 10px;
  background: var(--bax-surface-2);
  color: var(--bax-soft);
}
.tag.high { background: color-mix(in srgb, var(--bax-good) 20%, transparent); color: var(--bax-good); }
.tag.low { background: color-mix(in srgb, var(--bax-warn) 20%, transparent); color: var(--bax-warn); }
.links-box { display: grid; gap: 4px; }
.links-title { font-size: 11px; color: var(--bax-muted); }
.link-chips { display: flex; flex-wrap: wrap; gap: 4px 6px; }
.link-chip {
  padding: 2px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-soft);
  font-size: 11px;
}
.hint { margin: 0; color: var(--bax-muted); }
.error { margin: 0; color: var(--bax-bad); }
</style>
