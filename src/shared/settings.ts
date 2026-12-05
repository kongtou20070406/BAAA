// 界面设置。引擎只负责保存和分发（键以 ui. 开头），内容由界面自己定义。
// ui.hotkeys、ui.alerts、ui.diag 与 ui.overlay 的部分开关也由 Rust 外壳读取，两侧的默认值保持一致。

import { computed, type ComputedRef, type ShallowRef } from "vue";

import { type Appearance, defaultAppearance } from "./appearance";
import type { PlayerColorSlot } from "./report-player-colors";
import type { JsonValue } from "./bindings/serde_json/JsonValue";
import type { Snapshot } from "./bindings/Snapshot";
import { commands } from "./engine";
import { upgradeRadarBaselines } from "./player-analysis";

// 固定快捷键，与 src-tauri/src/hotkeys.rs 一致。
export const AR_TOGGLE_HOTKEY = "Ctrl+Alt+G";

export interface OverlayAppearance {
  /** 背景不透明度，0.3～1 */
  opacity: number;
  /** 不透明度 0.4～1，供地面 AR 点位使用。 */
  arOpacity: number;
  /** 渐变起点距左边缘的宽度比例，0～1 */
  fadePosition: number;
  /** 左边缘保留的背景不透明度比例，0～1 */
  fadeEndOpacity: number;
  /** 整体缩放，0.8～1.5 */
  scale: number;
  width: number;
  /** 展开玩家列表；收起时只显示计时与两队均分 */
  expanded: boolean;
  /** 启用战机冷却预测、敌方机型提示和核弹预警 */
  airPredictionEnabled: boolean;
  /** 空军计时最小化成一行摘要 */
  airMinimized: boolean;
  /** 对局中自动覆盖游戏顶部原版计分栏，背景不透明度自动 100% */
  coverTopHud: boolean;
  autoExpand: boolean;
  collapseBeforeBattleSecs: number;
  animations: boolean;
  /** 拖动松手后靠近屏幕边缘时贴边，改变大小时保持贴边。外壳读取，默认值与 src-tauri/src/overlay.rs 一致 */
  snapEdges: boolean;
}

export interface AlertSettings {
  /** 提醒时响铃 */
  sound: boolean;
  /** 提醒时如果悬浮窗被隐藏，把它显示出来 */
  showOverlay: boolean;
}

export interface Hotkeys {
  toggleOverlay: string;
  toggleLock: string;
  toggleUnitLookup: string;
  toggleMapBrief: string;
  triggerRadarPacer: string;
}

export interface DiagSettings {
  /** 诊断档位：standard 记录生命周期与状态变化，verbose 再加上每次请求与每个事件 */
  level: "off" | "standard" | "verbose";
}

export interface ComplianceSettings {
  /** L0 零风险：静态兵种目录、22 张地形简报、本地日志/卡组与赛后复盘（默认开） */
  l0OfflineTools: boolean;
  /** L1 己方 HUD 战场副官：显式免责开关，默认关闭；仅读己方顶栏计分与右下角己方在场飞机 HUD */
  l1OwnHudAdjutant: boolean;
  /** L1 副官分级短提示音 */
  l1SoundEnabled: boolean;
  /** L1 副官紧急语音播报（默认关闭，仅高优事件播报极短指令） */
  l1VoiceEnabled: boolean;
  /** L2 敌方标记扫描：默认关闭，联机/排位强警示；未开启时不执行敌机红标像素扫描 */
  l2EnemyMarkerScan: boolean;
  arGroundOverlay: boolean;
}

export interface DataSourceSettings {
  /** 是否走系统代理访问 STB / BATrace 数据源（直连海外超时时开启，立即生效） */
  useSystemProxy: boolean;
}

export interface ByokAdvisorSettings {
  /** 是否启用外部 BYOK 大模型生成首波出兵单（默认关闭，关闭时走 100% 本地规则引擎） */
  enabled: boolean;
  provider: "openai" | "gemini" | "ollama";
  baseUrl: string;
  model: string;
  apiKey: string;
}

/** 皮肤与个人调整，字段见 appearance.ts；读出来以后先用 normalizeAppearance 整理 */
export type SkinSettings = Appearance;

interface Settings {
  "ui.gameLifecycle": { exitWithGame: boolean };
  "ui.radarBaselines": Record<string, number>;
  "ui.reportPlayerColors": { enabled: boolean } & Partial<Record<PlayerColorSlot, string>>;
  "ui.skin": SkinSettings;
  "ui.sortie": { height: number; playersHeight: number };
  "ui.overlay": OverlayAppearance;
  "ui.alerts": AlertSettings;
  "ui.hotkeys": Hotkeys;
  "ui.diag": DiagSettings;
  "ui.dataSources": DataSourceSettings;
  "ui.compliance": ComplianceSettings;
  "ui.byokAdvisor": ByokAdvisorSettings;
}

export const defaults: Settings = {
  "ui.gameLifecycle": { exitWithGame: false },
  "ui.radarBaselines": {},
  "ui.reportPlayerColors": { enabled: false },
  "ui.skin": defaultAppearance,
  "ui.sortie": { height: 600, playersHeight: 400 },
  "ui.overlay": {
    opacity: 1, arOpacity: 0.82, fadePosition: 0.5, fadeEndOpacity: 0.2, scale: 1, width: 340,
    expanded: true, airPredictionEnabled: false, airMinimized: false, coverTopHud: true, autoExpand: true, collapseBeforeBattleSecs: 60, animations: true, snapEdges: true,
  },
  "ui.alerts": { sound: true, showOverlay: true },
  "ui.hotkeys": {
    toggleOverlay: "Ctrl+Alt+B",
    toggleLock: "Ctrl+Alt+L",
    toggleUnitLookup: "Ctrl+Alt+U",
    toggleMapBrief: "Ctrl+Alt+M",
    triggerRadarPacer: "Ctrl+Alt+R",
  },
  "ui.diag": { level: "standard" },
  "ui.dataSources": { useSystemProxy: false },
  "ui.compliance": {
    l0OfflineTools: true,
    l1OwnHudAdjutant: false,
    l1SoundEnabled: true,
    l1VoiceEnabled: false,
    l2EnemyMarkerScan: false,
    arGroundOverlay: false,
  },
  "ui.byokAdvisor": {
    enabled: false,
    provider: "openai",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o-mini",
    apiKey: "",
  },
};

type Key = keyof typeof defaults;

/** 读一项设置，缺的字段用默认值补上。 */
export function useSetting<K extends Key>(
  snapshot: ShallowRef<Snapshot | null>,
  key: K,
): ComputedRef<(typeof defaults)[K]> {
  return computed(() => {
    const saved = snapshot.value?.ui[key];
    const base = defaults[key];
    if (saved && typeof saved === "object" && !Array.isArray(saved)) {
      return { ...base, ...(saved as object) } as (typeof defaults)[K];
    }
    return base;
  });
}

export function useRadarBaselines(snapshot: ShallowRef<Snapshot | null>) {
  const saved = useSetting(snapshot, "ui.radarBaselines");
  return computed(() => upgradeRadarBaselines(saved.value));
}

/** 改一项设置的部分字段。 */
export function saveSetting<K extends Key>(
  current: (typeof defaults)[K],
  key: K,
  patch: Partial<(typeof defaults)[K]>,
): Promise<void> {
  return commands.setUiSetting(key, { ...current, ...patch } as unknown as JsonValue);
}
