<script setup lang="ts">
// ECharts 的薄封装。只注册用到的图表与组件，图表库只在主窗口按需加载（ADR-0006）。
import { BarChart, LineChart, LinesChart, ScatterChart } from "echarts/charts";
import { DataZoomInsideComponent, GridComponent, LegendComponent, TooltipComponent, MarkAreaComponent, MarkLineComponent } from "echarts/components";
import * as echarts from "echarts/core";
import type { EChartsCoreOption } from "echarts/core";
import { SVGRenderer } from "echarts/renderers";
import { onBeforeUnmount, onMounted, ref, watch } from "vue";

echarts.use([BarChart, LineChart, LinesChart, ScatterChart, GridComponent, LegendComponent, TooltipComponent, MarkAreaComponent, MarkLineComponent, DataZoomInsideComponent, SVGRenderer]);

const props = defineProps<{ option: EChartsCoreOption; height: number; label: string; animatedUpdates?: boolean }>();
const emit = defineEmits<{ select: [seriesId: string, dataIndex: number] }>();

const el = ref<HTMLDivElement | null>(null);
let chart: echarts.ECharts | null = null;
let observer: ResizeObserver | null = null;
let resizeFrame = 0;

function resetZoom() {
  chart?.dispatchAction({ type: "dataZoom", start: 0, end: 100 });
}
defineExpose({ resetZoom });

onMounted(() => {
  if (!el.value) return;
  chart = echarts.init(el.value, null, { renderer: "svg" });
  chart.setOption(props.option);
  chart.on("click", (event) => {
    if (event.componentType === "series" && typeof event.seriesId === "string" && typeof event.dataIndex === "number") {
      emit("select", event.seriesId, event.dataIndex);
    }
  });
  observer = new ResizeObserver(() => { cancelAnimationFrame(resizeFrame); resizeFrame = requestAnimationFrame(() => chart?.resize()); });
  observer.observe(el.value);
});

watch(
  () => props.option,
  (option) => chart?.setOption(option, props.animatedUpdates ? { replaceMerge: ["series"] } : { notMerge: true }),
);

watch(
  () => props.height,
  () => requestAnimationFrame(() => chart?.resize()),
);

onBeforeUnmount(() => {
  observer?.disconnect();
  cancelAnimationFrame(resizeFrame);
  chart?.dispose();
  chart = null;
});
</script>

<template>
  <div ref="el" class="chart" role="img" :aria-label="label" :style="{ height: `${height}px` }" />
</template>

<style scoped>
.chart {
  width: 100%;
}
</style>
