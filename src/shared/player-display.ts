import type { Snapshot } from "./bindings/Snapshot";
import type { JsonValue } from "./bindings/serde_json/JsonValue";

export const displayPages = {
  match: "当前对局", overlay: "悬浮窗", history: "比赛记录", sidebar: "玩家边栏", profile: "玩家档案",
} as const;
export type DisplayPage = keyof typeof displayPages;
export const ratingModes = { off: "关闭", strength: "实力评级", maggot: "蛆指数" } as const;
export type RatingMode = keyof typeof ratingModes;
export const overlayModes = { global: "跟随全局", compact: "精简", custom: "自定义" } as const;
export type OverlayMode = keyof typeof overlayModes;
export type Placement = "row" | "hover" | "hidden";

export const badgeNames: Record<string, string> = {
  作: "作者", 挂: "出兵或冷却超限", 疑: "疑似出兵分异常", 标: "社区标记", 远: "远程火力异常", 效: "单位击杀效率",
  小: "疑似小号", 空: "固定翼补给占比", 车: "疑似组排",
};
export const badgeGroups = [
  { name: "战报异常", symbols: ["挂", "疑", "远", "效", "空"] },
  { name: "社区标记", symbols: ["标"] },
  { name: "身份与组队", symbols: ["作", "小", "车"] },
];
export const features = ["unitPreference", ...Object.keys(badgeNames)];
export function featureName(key: string) {
  return key === "unitPreference" ? "单位偏好" : badgeNames[key] ?? key;
}

export type PageOverride = { rating?: RatingMode; placements?: Record<string, Placement> };
export type DisplaySettings = {
  rating: RatingMode;
  hidden: string[];
  overlay: OverlayMode;
  pages: Partial<Record<DisplayPage, PageOverride>>;
};
export const displaySettingsKey = "ui.playerDisplay";
const pageIds = Object.keys(displayPages) as DisplayPage[];
const defaults = (): DisplaySettings => ({ rating: "off", hidden: [], overlay: "global", pages: {} });
const isRating = (value: unknown): value is RatingMode => value === "off" || value === "strength" || value === "maggot";
const object = (v: JsonValue | undefined): Record<string, JsonValue> =>
  v != null && typeof v === "object" && !Array.isArray(v) ? v : {};

function savedSettings(value: JsonValue): DisplaySettings {
  const raw = object(value);
  const settings = defaults();
  if (isRating(raw.rating)) settings.rating = raw.rating;
  if (raw.overlay === "custom" || raw.overlay === "compact") settings.overlay = raw.overlay;
  const hidden = raw.hidden;
  if (Array.isArray(hidden)) settings.hidden = features.filter(key => hidden.includes(key));
  for (const page of pageIds) {
    const saved = object(object(raw.pages)[page]);
    const options: PageOverride = {};
    if (isRating(saved.rating)) options.rating = saved.rating;
    for (const [key, place] of Object.entries(object(saved.placements))) {
      if (!features.includes(key) || (page === "history" && key !== "unitPreference")) continue;
      if (place === "row" || place === "hidden" || (page === "overlay" && place === "hover")) {
        (options.placements ??= {})[key] = place;
      }
    }
    if (Object.keys(options).length) settings.pages[page] = options;
  }
  return settings;
}

// Promote common legacy choices to global defaults and retain every page's effective display.
function fromLegacy(ui: Snapshot["ui"]): DisplaySettings {
  const settings = defaults();
  const modeFor = (page: DisplayPage) => ui[`ui.playerDisplay.${page}.ratingMode`];
  const modes = pageIds.map(page => modeFor(page)).map(mode => isRating(mode) ? mode : "off");
  const count = (mode: RatingMode) => modes.filter(value => value === mode).length;
  for (const mode of Object.keys(ratingModes) as RatingMode[]) {
    if (count(mode) > count(settings.rating)) settings.rating = mode;
  }
  for (const [i, page] of pageIds.entries()) {
    if (modes[i] !== settings.rating) settings.pages[page] = { rating: modes[i] };
  }
  for (const key of features) {
    const pages = pageIds.filter(page => page !== "history" || key === "unitPreference");
    const disabled = pages.filter(page => ui[`ui.playerDisplay.${page}.${key}`] === false);
    const hidden = disabled.length > pages.length / 2;
    if (hidden) settings.hidden.push(key);
    for (const page of pages) {
      if (disabled.includes(page) === hidden) continue;
      const options = settings.pages[page] ??= {};
      (options.placements ??= {})[key] = hidden ? "row" : "hidden";
    }
  }
  if (settings.pages.overlay) settings.overlay = "custom";
  return settings;
}

const cache = new WeakMap<Snapshot["ui"], DisplaySettings>();
export function displaySettings(snapshot: Snapshot | null): DisplaySettings {
  if (!snapshot) return defaults();
  const ui = snapshot.ui;
  const known = cache.get(ui);
  if (known) return known;
  const raw = ui[displaySettingsKey];
  const settings = raw && typeof raw === "object" && !Array.isArray(raw) ? savedSettings(raw) : fromLegacy(ui);
  cache.set(ui, settings);
  return settings;
}

export function pageRating(settings: DisplaySettings, page: DisplayPage): RatingMode {
  if (page === "overlay" && settings.overlay !== "custom") return settings.rating;
  return settings.pages[page]?.rating ?? settings.rating;
}
export function ratingMode(snapshot: Snapshot | null, page: DisplayPage): RatingMode {
  return pageRating(displaySettings(snapshot), page);
}

export function placement(settings: DisplaySettings, page: DisplayPage, key: string): Placement {
  if (page === "history" && key !== "unitPreference") return "hidden";
  if (page !== "overlay" || settings.overlay === "custom") {
    const override = settings.pages[page]?.placements?.[key];
    if (override) return override;
  }
  if (settings.hidden.includes(key)) return "hidden";
  if (page === "overlay" && settings.overlay === "compact" && !["挂", "疑", "标"].includes(key)) return "hover";
  return "row";
}
export function shown(snapshot: Snapshot | null, page: DisplayPage, key: string) {
  return placement(displaySettings(snapshot), page, key) !== "hidden";
}
