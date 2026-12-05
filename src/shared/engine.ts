// 与 Rust 一侧通信。业务状态只在 Rust 里维护，这里只订阅快照、转发命令（ADR-0004）。

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { shallowRef, type ShallowRef } from "vue";

import type { HistoryRow } from "./bindings/HistoryRow";
import type { ImportSummary } from "./bindings/ImportSummary";
import type { MatchReportView } from "./bindings/MatchReportView";
import type { MatchDestructions } from "./bindings/MatchDestructions";
import type { MatchReplay } from "./bindings/MatchReplay";
import type { ReplaySceneFile } from "./bindings/ReplaySceneFile";
import type { PlayerDetail } from "./bindings/PlayerDetail";
import type { PlayerHit } from "./bindings/PlayerHit";
import type { PlayerSearchResponse } from "./bindings/PlayerSearchResponse";
import type { PlayerSearchHit } from "./bindings/PlayerSearchHit";
import type { ReminderPreset } from "./bindings/ReminderPreset";
import type { ReminderRule } from "./bindings/ReminderRule";
import type { DeckCooldownEstimate } from "./bindings/DeckCooldownEstimate";
import type { DeckHealthAudit } from "./bindings/DeckHealthAudit";
import type { OpenerPlan } from "./bindings/OpenerPlan";
import type { SpecOption } from "./bindings/SpecOption";
import type { SpottingQuery } from "./bindings/SpottingQuery";
import type { SpottingResult } from "./bindings/SpottingResult";
import type { ThreatBrief } from "./bindings/ThreatBrief";
import type { UnitSpec } from "./bindings/UnitSpec";
import type { JsonValue } from "./bindings/serde_json/JsonValue";
import type { Snapshot } from "./bindings/Snapshot";
import type { StrengthRating } from "./bindings/StrengthRating";

export interface AxisDistribution { values: number[]; matches: number; playerGames: number }
export type RadarDistributions = Partial<Record<string, AxisDistribution>>;

export type OverlayAction = "unit-lookup" | "map-brief" | "radar-pacer";

export type DeckCategory =
  | "recon"
  | "infantry"
  | "groundCombatVehicles"
  | "support"
  | "logistic"
  | "helicopters"
  | "aircrafts";

export interface AirLoadoutView {
  unitId: number;
  name: string;
  country: string;
  cost: number;
  unscathed: number;
  outOfAmmo: number;
  destroyed: number;
  nuke: boolean;
  options: string[];
}

export interface OwnDeckCardView {
  category: DeckCategory;
  unitId: number;
  name: string;
  count: number;
  cost: number;
  opticsGround: number;
  opticsLowAlt: number;
  opticsHighAlt: number;
  stealth: number;
  radarLowAlt: number;
  radarHighAlt: number;
  isAirDefenseRadar: boolean;
  airLoadout: AirLoadoutView | null;
  groundCooldown: DeckCooldownEstimate | null;
  transportId: number | null;
  transportName: string | null;
  transportCount: number;
}

export type OwnDeckSource = "matchLog" | "manual" | "previewFallback" | "none";

export interface OpenerAnchorContext {
  objective: string;
  kind: string;
  rationale: string;
}

export interface ByokAdvisorConfig {
  enabled: boolean;
  provider: "openai" | "gemini" | "ollama";
  baseUrl: string;
  model: string;
  apiKey: string;
}

export interface OwnDeckBrief {
  deckName: string | null;
  deckSource: OwnDeckSource;
  decksDirPath: string | null;
  availableDecks: string[];
  spec1: number | null;
  spec2: number | null;
  liveGameVersion: string | null;
  airCatalogVersion: string;
  groundCooldownCatalogVersion: string;
  cards: OwnDeckCardView[];
  radarCardCount: number;
  totalCards: number;
}

const SNAPSHOT_EVENT = "bax://snapshot";
const APP_STATUS_EVENT = "bax://app";
const OVERLAY_ACTION_EVENT = "bax://overlay-action";

export interface HudCover {
  active: boolean;
  width: number;
  height: number;
}

/** 外壳自己的状态：悬浮窗与快捷键。对应 src-tauri/src/app.rs 的 AppStatus。 */
export interface AppStatus {
  update: {
    currentVersion: string; canInstall: boolean; automatic: boolean; build: string;
    state: string; version: string | null; notes: string | null;
    downloaded: number; total: number | null; message: string;
  };
  overlayVisible: boolean;
  overlayLocked: boolean;
  /** 注册失败的快捷键及原因 */
  hotkeyErrors: string[];
  dataDir: string;
  /** 诊断日志目录；不写诊断日志时为空 */
  diagDir: string;
  /** 诊断档位被什么锁定（环境变量或启动参数）；没有锁定时为 null */
  diagLockedBy: string | null;
  /** 诊断日志写不了时的原因 */
  diagError: string | null;
}

const snapshot = shallowRef<Snapshot | null>(null);
const appStatus = shallowRef<AppStatus | null>(null);
export const archivedReplay = shallowRef<{ matchId: number } | null>(null);
let subscribed: Promise<void> | null = null;

function replayArchived<T extends MatchReplay | null>(replay: T): T {
  if (replay) archivedReplay.value = { matchId: replay.matchId };
  return replay;
}

function acceptSnapshot(next: Snapshot) {
  // 事件与主动读取可能乱序到达，以修订号为准
  const current = snapshot.value;
  if (!current || next.revision >= current.revision) {
    snapshot.value = next;
  }
}

function subscribe(): Promise<void> {
  subscribed ??= (async () => {
    await listen<Snapshot>(SNAPSHOT_EVENT, (event) => acceptSnapshot(event.payload));
    await listen<AppStatus>(APP_STATUS_EVENT, (event) => {
      appStatus.value = event.payload;
    });
    const [first, status] = await Promise.all([
      invoke<Snapshot>("get_snapshot"),
      invoke<AppStatus>("get_app_status"),
    ]);
    acceptSnapshot(first);
    appStatus.value ??= status;
  })();
  return subscribed;
}

/** 引擎的最新快照。窗口里所有组件共用同一份订阅。 */
export function useSnapshot(): ShallowRef<Snapshot | null> {
  void subscribe();
  return snapshot;
}

/** 外壳的最新状态。 */
export function useAppStatus(): ShallowRef<AppStatus | null> {
  void subscribe();
  return appStatus;
}

/** 订阅来自全局战术快捷键的悬浮窗动作（unit-lookup / map-brief / radar-pacer）。 */
export function onOverlayAction(handler: (action: OverlayAction) => void): Promise<() => void> {
  return listen<OverlayAction>(OVERLAY_ACTION_EVENT, (event) => handler(event.payload));
}

export interface SourceCheck {
  name: string;
  available: boolean;
  message: string;
  latencyMs: number;
  checkedAt: number;
}

export const commands = {
  getGameAutostart: () => invoke<boolean>("get_game_autostart"),
  setGameAutostart: (enabled: boolean) => invoke<void>("set_game_autostart", { enabled }),
  checkDataSources: () => invoke<SourceCheck[]>("check_data_sources"),
  setAutomaticUpdates: (enabled: boolean) => invoke<void>("set_automatic_updates", { enabled }),
  checkUpdate: () => invoke<void>("check_update"),
  installUpdate: () => invoke<void>("install_update"),
  openReleases: () => invoke<void>("open_releases"),
  refreshPlayers: () => invoke<void>("refresh_players"),
  pickLogDir: () => invoke<string | null>("pick_log_dir"),
  pickLogFiles: (multiple: boolean) => invoke<string[]>("pick_log_files", { multiple }),
  setLogFile: (file: string) => invoke<void>("set_log_file", { file }),
  setLogDir: (dir: string | null) => invoke<void>("set_log_dir", { dir }),
  setReminders: (rules: ReminderRule[]) => invoke<void>("set_reminders", { rules }),
  reserveReminderId: () => invoke<number>("reserve_reminder_id"),
  /** 此刻处于正式开局后多少毫秒，准备阶段里为负数。 */
  calibrate: (elapsedMs: number) => invoke<void>("calibrate", { elapsedMs }),
  setUiSetting: (key: string, value: JsonValue) => invoke<void>("set_ui_setting", { key, value }),
  setOverlayLocked: (locked: boolean) => invoke<void>("set_overlay_locked", { locked }),
  dismissEnemyAirTimer: (key: string) => invoke<void>("dismiss_enemy_air_timer", { key }),
  getOverlayCover: () => invoke<HudCover>("get_overlay_cover"),
  /** 锁按钮的位置，物理像素，相对窗口左上角；锁定后鼠标在这里时仍可点击。 */
  setOverlayHotspot: (
    hotspot: { x: number; y: number; width: number; height: number } | null,
    /** 锁定后同样要能点的其它区域（空军计时） */
    extra: { x: number; y: number; width: number; height: number }[] = [],
  ) => invoke<void>("set_overlay_hotspot", { hotspot, extra }),
  setOverlayVisible: (visible: boolean) => invoke<void>("set_overlay_visible", { visible }),
  /** 切换悬浮窗的可逆键盘输入焦点（打开搜索抽屉时获焦，关闭/Esc 时无感还给游戏）。 */
  setOverlayInputFocus: (enabled: boolean) => invoke<void>("set_overlay_input_focus", { enabled }),
  /** 按内容调整悬浮窗大小，逻辑像素。开启吸附边缘时外壳保持贴着的边。 */
  fitOverlay: (width: number, height: number, tooltipTop: number | null) => invoke<void>("fit_overlay", { width, height, tooltipTop }),
  openMainWindow: () => invoke<void>("open_main_window"),
  openBatracePlayer: (id: number) => invoke<void>("open_batrace_player", { id }),
  openDiagDir: () => invoke<void>("open_diag_dir"),
  /** 导出诊断包，返回文件路径。 */
  exportDiag: () => invoke<string>("export_diag"),
  /** 前端错误交给 Rust 写进诊断日志（ADR-0007）。 */
  reportUiError: (kind: string, message: string, stack: string | null) =>
    invoke<void>("report_ui_error", { kind, message, stack }),
  /** 长期库里没有这名玩家时为 null。 */
  radarDistributions: () => invoke<RadarDistributions>("radar_distributions"),
  playerFights: (id: number) => invoke<import("./bindings/PlayerFightArchive").PlayerFightArchive>("player_fights", { id }),
  maggotScores: (ids: number[]) => invoke<Partial<Record<number, number>>>("maggot_scores", { ids }),
  strengthRatings: (ids: number[]) => invoke<Partial<Record<number, StrengthRating>>>("strength_ratings", { ids }),
  /** 取这名玩家的比赛摘要并重算评级；之后 strengthRatings 的结果也包含这些摘要。 */
  lookupStrength: (id: number) => invoke<StrengthRating | null>("lookup_strength", { id }),
  unitPreferences: (ids: number[]) => invoke<Partial<Record<number, import("./bindings/UnitPreference").UnitPreference>>>("unit_preferences", { ids }),
  syncPlayerFights: (id: number, limit: number) => invoke<string>("sync_player_fights", { id, limit }),
  stopPlayerFights: (id: number) => invoke<void>("stop_player_fights", { id }),
  playerDetail: (id: number) => invoke<PlayerDetail | null>("player_detail", { id }),
  /** 默认本机优先，然后按同场次数排序；筛选在分页前执行。 */
  searchPlayers: (query: string, limit = 50, sort = "recent", filter = "all", offset = 0) => invoke<PlayerHit[]>("search_players", { query, limit, sort, filter, offset }),
  searchBatracePlayers: (query: string) => invoke<PlayerSearchResponse>("search_batrace_players", { query }),
  cachedBadgeProfiles: (ids: number[]) => invoke<Record<number, import("./bindings/BadgeProfile").BadgeProfile>>("cached_badge_profiles", { ids }),
  saveBatracePlayer: (hit: PlayerSearchHit) => invoke<void>("save_batrace_player", { hit }),
  /** 内容为空时删除备注。 */
  setPlayerFavorite: (id: number, favorite: boolean) => invoke<void>("set_player_favorite", { id, favorite }),
  setNote: (id: number, body: string) => invoke<void>("set_note", { id, body }),
  refreshPlayer: (id: number) => invoke<void>("refresh_player", { id }),
  /** 比赛记录，新的在前，带战报状态。 */
  matchHistory: (limit = 100, offset = 0, query = "", player: number | null = null) => invoke<HistoryRow[]>("match_history", { limit, offset, query, player }),
  /** 一场比赛的战后分析；还没有战报时为 null。 */
  matchReport: (id: number) => invoke<MatchReportView | null>("match_report", { id }),
  matchDestructions: (id: number) => invoke<MatchDestructions | null>("match_destructions", { id }),
  matchReplay: (id: number) => invoke<MatchReplay | null>("match_replay", { id }),
  hasMatchReplay: (id: number) => invoke<boolean>("has_match_replay", { id }),
  /** 本场回放整理成的场景，供回放查看器播放；本机没有回放时为 null。 */
  replayScene: (id: number) => invoke<ReplaySceneFile | null>("replay_scene", { id }),
  importReplay: (id: number) => invoke<MatchReplay | null>("import_replay", { id }).then(replayArchived),
  downloadReplay: (id: number) => invoke<MatchReplay>("download_replay", { id }).then(replayArchived),
  locateMatchFile: (id: number) => invoke<{ kind: "gameLog" | "report"; path: string }>("locate_match_file", { id }),
  revealFileLocation: (path: string) => invoke<void>("reveal_file_location", { path }),
  openMatchReportFile: (id: number) => invoke<string>("open_match_report_file", { id }),
  /** 立即去取战报，取不到时按时间表继续等。 */
  fetchReport: (id: number) => invoke<void>("fetch_report", { id }),
  /** 省略文件时导入当前目录里的全部游戏日志。 */
  importHistory: (files?: string[]) => invoke<ImportSummary>("import_history", { files }),
  /** 1.3.0 兵种目录速查（支持去符号规范化、中文简称与兵种分类筛选）。 */
  searchUnitSpecs: (query: string, limit = 24, filter: string | null = null) =>
    invoke<UnitSpec[]>("search_unit_specs", { query, filter, limit }),
  listSpecializations: () => invoke<SpecOption[]>("list_specializations"),
  getUnitSpec: (id: number) => invoke<UnitSpec | null>("get_unit_spec", { id }),
  /** 计算两单位在无遮挡通视线下的双向发现距离（UI 米）。 */
  computeMutualSpotting: (query: SpottingQuery) => invoke<SpottingResult | null>("compute_mutual_spotting", { query }),
  /** 读取己方本地 7 类完整卡组、1.3.0 空军与版本门控地面/直升机冷却及雷达暴露清单。 */
  getOwnDeckBrief: (deckName: string | null = null) => invoke<OwnDeckBrief>("get_own_deck_brief", { deckName }),
  /** 基于敌方专精列表与己方卡组生成赛前威胁画像与反制缺口。 */
  getThreatBrief: (enemySpecIds: number[], deckName: string | null = null) =>
    invoke<ThreatBrief>("get_threat_brief", { enemySpecIds, deckName }),
  /** 离线 L0 卡组健康体检（6 项编制缺口 + 三档造价曲线 + 首波 1000 分铺场可行性）。 */
  getDeckHealth: (deckName: string | null = null) =>
    invoke<DeckHealthAudit>("get_deck_health", { deckName }),
  /** 首波出兵单生成：默认走纯本地规则引擎，开启 BYOK 后调用外部模型并经过白名单/份数/预算硬校验（0 幻觉）。 */
  generateOpenerPlan: (params: {
    deckName?: string | null;
    mapName?: string | null;
    objectives: string[];
    anchors: OpenerAnchorContext[];
    enemySpecIds: number[];
    budget?: number;
    byok?: ByokAdvisorConfig | null;
  }) => invoke<OpenerPlan>("generate_opener_plan", {
    deckName: params.deckName ?? null,
    mapName: params.mapName ?? null,
    objectives: params.objectives,
    anchors: params.anchors,
    enemySpecIds: params.enemySpecIds,
    budget: params.budget ?? 1000,
    byok: params.byok ?? null,
  }),
  /** 获取排位 45 分钟三阶段预设提醒模板。 */
  getRankedReminderPresets: () => invoke<ReminderPreset[]>("get_ranked_reminder_presets"),
};

/** 把命令的失败原因转成一句话。 */
export function errorText(error: unknown): string {
  return typeof error === "string" ? error : error instanceof Error ? error.message : String(error);
}
