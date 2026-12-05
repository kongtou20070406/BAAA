import { computed } from "vue";
import { appearanceRevision } from "../shared/skin";
import { normalizeHex } from "../shared/appearance";
import { reportPlayerDefaults, type PlayerColorSlot } from "../shared/report-player-colors";
import { useSnapshot } from "../shared/engine";
import { useSetting } from "../shared/settings";

function cssVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

export const colors = computed(() => {
  // 依赖外观：换皮肤或改了个人颜色、字号后重新取值，图表跟着换
  void appearanceRevision.value;
  const scale = Number(cssVar("--bax-font-scale"));
  return {
    /** 图表文字按主窗口字号缩放 */
    fontScale: Number.isFinite(scale) && scale > 0 ? scale : 1,
    fg: cssVar("--bax-fg"),
    muted: cssVar("--bax-muted"),
    faint: cssVar("--bax-faint"),
    grid: cssVar("--bax-border"),
    surface: cssVar("--bax-surface"),
    surface2: cssVar("--bax-surface-2"),
    friend: cssVar("--bax-friend"),
    foe: cssVar("--bax-foe"),
    alpha: cssVar("--bax-alpha"),
    bravo: cssVar("--bax-bravo"),
  };
});

export function useReportPalette() {
  const settings = useSetting(useSnapshot(), "ui.reportPlayerColors");
  const customEnabled = computed(() => settings.value.enabled === true);
  const palette = computed(() => {
    const slots = { self: colors.value.friend, ...reportPlayerDefaults };
    for (const key of Object.keys(slots) as PlayerColorSlot[]) {
      slots[key] = normalizeHex(settings.value[key]) ?? slots[key];
    }
    return slots;
  });
  return { settings, customEnabled, palette };
}

export const axisCommon = computed(() => ({
  axisLine: { lineStyle: { color: colors.value.faint } },
  axisTick: { show: false },
  axisLabel: { color: colors.value.muted, fontSize: 11 * colors.value.fontScale },
  splitLine: { lineStyle: { color: colors.value.grid } },
}));

export const tooltipCommon = computed(() => ({
  backgroundColor: colors.value.surface2,
  borderColor: colors.value.grid,
  textStyle: { color: colors.value.fg, fontSize: 12 * colors.value.fontScale },
  confine: true,
}));

export function escapeChartText(text: string): string {
  return text.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
}
