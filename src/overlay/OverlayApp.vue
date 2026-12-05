<script setup lang="ts">
import { overlayTooltipKey } from "../shared/overlay-tooltip";
import ReplayRoster from "./ReplayRoster.vue";
import PlayerNameHover from "./PlayerNameHover.vue";
import BattleStrip from "./BattleStrip.vue";
import { useBattle, type BattleStatus } from "../shared/battle";
import { alertText } from "../shared/battle-text";
import AirPanel from "./AirPanel.vue";
import { useAir } from "../shared/air";
import { justReady, shortPlane } from "../shared/air-timers";
import { overlayItems, rosterGroups, type RosterRow } from "../shared/roster";
import type { NameStatus } from "../shared/bindings/NameStatus";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { computed, nextTick, onBeforeUpdate, onMounted, onUnmounted, onUpdated, provide, ref, watch } from "vue";

import { commands, errorText, onOverlayAction, useAppStatus, useSnapshot, type HudCover } from "../shared/engine";
import UnitLookupPanel from "../shared/UnitLookupPanel.vue";
import MapBriefCard from "../shared/MapBriefCard.vue";
import { inferLiveMapLayout } from "../shared/map-brief";
import ThreatDeckCard from "../shared/ThreatDeckCard.vue";
import {
  createManualTimer,
  createRadarPacer,
  evaluateRadarPacer,
  isManualTimerDone,
  manualTimerRemainingSecs,
  pruneExpiredTimers,
  TACTICAL_TIMER_PRESETS,
  toggleRadarPacer,
  type ManualCooldownTimer,
} from "../shared/tactical-timers";
import { fetchText, mmss, overlayEncounters, percent, phaseNames, rating } from "../shared/format";
import { saveSetting, useSetting } from "../shared/settings";
import { useSkin } from "../shared/skin";
import { useNow } from "../shared/useNow";
import { useCurrentReport } from "../shared/useCurrentReport";
import { logStatus, rosterSummary, waitingSummary } from "../shared/match-presentation";
import AnimatedNumber from "../shared/AnimatedNumber.vue";
import PlayerBadges from "../shared/PlayerBadges.vue";
import UnitPreferenceBadge from "../shared/UnitPreferenceBadge.vue";
import { usePlayerValues } from "../shared/usePlayerValues";
import PlayerRatingBadge from "../shared/PlayerRatingBadge.vue";
import { usePlayerRatings } from "../shared/usePlayerRatings";
import { displaySettings, placement, shown } from "../shared/player-display";
import { OverlayAutomation } from "../shared/overlay-automation";
import {
  AdjutantEngine,
  shouldAutoCollapseOpenerDrawer,
  type AdjutantDirective,
  type AdjutantTone,
} from "../shared/adjutant";

const snapshot = useSnapshot();
const playerDisplay = computed(() => displaySettings(snapshot.value));
const preferencePlace = computed(() => placement(playerDisplay.value, "overlay", "unitPreference"));
const status = useAppStatus();
useSkin(snapshot);
const appearance = useSetting(snapshot, "ui.overlay");
const compliance = useSetting(snapshot, "ui.compliance");
const now = useNow(250);

const replay = computed(() => snapshot.value?.replay ?? null);
const current = computed(() => replay.value ? null : snapshot.value?.current ?? null);
const locked = computed(() => status.value?.overlayLocked ?? false);
const failure = ref<string | null>(null);
const expanded = ref(appearance.value.expanded);
const automaticMotion = ref(false);
function setExpanded(value: boolean, automatic = false) {
  if (expanded.value === value) return;
  automaticMotion.value = automatic;
  expanded.value = value;
}
const automation = new OverlayAutomation();
const { report: result, failure: reportFailure } = useCurrentReport(snapshot, () =>
  replay.value?.matchId ?? (current.value?.phase === "ended" ? current.value.matchId : null));
const displayMap = computed(() => replay.value
  ? replay.value.map ?? (result.value?.matchId === replay.value.matchId ? result.value.map : null)
  : current.value?.map);
const displaySelfTeam = computed(() => {
  const r = replay.value;
  if (!r) return current.value?.selfTeam;
  return r.players.find(p => p.id === snapshot.value?.selfId)?.team
    ?? (result.value?.matchId === r.matchId ? result.value.selfTeam : null);
});
const ratingResults = computed(() => new Map(result.value?.analysis?.players.map(p => [p.id, p]) ?? []));
const selfResult = computed(() => ratingResults.value.get(result.value?.selfId ?? snapshot.value?.selfId ?? -1));
const selfDelta = computed(() => {
  const p = selfResult.value;
  return p?.newRating != null && p.oldRating != null ? p.newRating - p.oldRating : null;
});
function deltaFor(id: number | null) {
  const p = id == null ? null : ratingResults.value.get(id);
  return p?.newRating != null && p.oldRating != null ? p.newRating - p.oldRating : null;
}
watch(() => appearance.value.expanded, value => setExpanded(value));
let replayId: number | null = null;
let beforeReplay = false;
watch([current, replay, appearance, now], () => {
  if (replay.value) {
    if (replayId == null) beforeReplay = expanded.value;
    if (replayId !== replay.value.matchId && appearance.value.autoExpand) setExpanded(true, true);
    replayId = replay.value.matchId;
    return;
  }
  if (replayId != null) {
    replayId = null;
    setExpanded(appearance.value.autoExpand ? beforeReplay : appearance.value.expanded);
  }
  const next = automation.update(current.value, appearance.value, now.value);
  if (next != null) setExpanded(next, true);
}, { immediate: true });

// ---------------------------------------------------------------- 计时

const elapsed = computed(() => {
  const clock = current.value?.clock;
  return clock ? now.value - clock.startAt : null;
});

const timer = computed(() => {
  const m = current.value;
  if (!m) return "";
  if (m.phase === "ended") return "已结束";
  if (elapsed.value == null) return m.rejoined ? "未校准" : "";
  return elapsed.value < 0 ? `准备 ${mmss(-elapsed.value)}` : mmss(elapsed.value);
});

/** 下一条还没到点的提醒。 */
const nextReminder = computed(() => {
  if (replay.value) return null;
  const list = snapshot.value?.reminders ?? [];
  const pending = list
    .filter((r) => r.enabled && r.outcome == null && r.fireAt != null && r.fireAt > now.value)
    .sort((a, b) => (a.fireAt ?? 0) - (b.fireAt ?? 0));
  const first = pending[0];
  return first && first.fireAt != null ? { label: first.label, inMs: first.fireAt - now.value } : null;
});

/** 15 秒内刚触发的提醒。 */
const activeAlert = computed(() => {
  const alert = snapshot.value?.alert;
  if (!alert || alert.matchId !== current.value?.matchId) return null;
  return now.value - alert.at < 15_000 ? alert : null;
});

// ---------------------------------------------------------------- 队伍

function beforeRating(p: RosterRow): number | null {
  return (p.id != null ? ratingResults.value.get(p.id)?.oldRating : null) ?? p.profile?.rating ?? null;
}
const teams = computed(() => rosterGroups(current.value)
  .map(g => {
    const values = g.players.flatMap(p => beforeRating(p) != null ? [beforeRating(p)!] : []);
    return { ...g, rated: values.length, averageValue: values.length ? values.reduce((a, b) => a + b, 0) / values.length : null };
  }));

/**
 * 名单排成一个列表：标题、玩家和只有昵称的连接都是其中一行，分队时已有的行滑到新位置。
 * 同一批新出现的行错开进场。延迟在行第一次出现时定下、之后不变：改动播放中的延迟会让动画跳帧。
 */
const staggers = new Map<string, number>();
const items = computed(() => {
  const list = overlayItems(current.value, teams.value);
  const live = new Set(list.map(item => item.key));
  for (const key of [...staggers.keys()]) if (!live.has(key)) staggers.delete(key);
  let fresh = 0;
  for (const item of list) {
    if (!staggers.has(item.key)) staggers.set(item.key, item.kind === "head" ? 0 : Math.min(fresh++, 11) * 42);
  }
  return list;
});
/** 已有相遇记录时可立即显示次数，其余数据随资料到达更新。 */
function statsReady(p: RosterRow) {
  return p.encounters.total > 0 || p.profile != null || p.fetch.state === "failed" || (!!current.value?.rosterKnown && p.fetch.state === "idle");
}
const pendingLabels: Record<NameStatus, string> = {
  searching: "查询中", missing: "未找到", unavailable: "查询失败",
};

/**
 * 行换位时滑过去而不是跳过去：分队、推测同队，或上方多出一行备注，都是同一批行换了位置。
 * 每次渲染前后各量一遍相对列表的位置，差值用一段位移动画补上。进出场的行自己有高度过渡，
 * 渲染当下不占位移，所以这里只会动到真正换了位置的行。
 * 没有用 TransitionGroup 自带的换位：它按屏幕坐标算位移，面板缩放不是 100% 时会算偏。
 */
const roster = ref<{ $el: HTMLElement } | null>(null);
let rowTops = new Map<string, number>();
function measureRows() {
  const list = roster.value?.$el;
  const tops = new Map<string, number>();
  if (!list) return tops;
  const origin = list.getBoundingClientRect().top;
  for (const row of list.children as HTMLCollectionOf<HTMLElement>) {
    if (row.dataset.key) tops.set(row.dataset.key, row.getBoundingClientRect().top - origin);
  }
  return tops;
}
onBeforeUpdate(() => { rowTops = measureRows(); });
onUpdated(() => {
  const list = roster.value?.$el;
  if (!list || !appearance.value.animations || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const tops = measureRows();
  // 量到的是屏幕像素，写进样式的是缩放前的像素。
  const zoom = (list as HTMLElement & { currentCSSZoom?: number }).currentCSSZoom || 1;
  for (const row of list.children as HTMLCollectionOf<HTMLElement>) {
    const before = rowTops.get(row.dataset.key ?? "");
    const after = tops.get(row.dataset.key ?? "");
    if (before == null || after == null || Math.abs(before - after) < 1) continue;
    const from = `translateY(${(before - after) / zoom}px)`;
    // 分队时多行同时换位，途中会互相穿过。跨得远的行在途中压暗一下，交叠的文字就不抢眼。
    const far = Math.abs(before - after) / zoom > row.offsetHeight * 1.5;
    row.animate(far
      ? [{ transform: from, opacity: 1 }, { opacity: 0.2, offset: 0.12 }, { opacity: 0.2, offset: 0.3 }, { transform: "translateY(0)", opacity: 1 }]
      : [{ transform: from }, { transform: "translateY(0)" }],
      { duration: 460, easing: "cubic-bezier(.16, 1, .3, 1)" });
  }
});

const preferences = usePlayerValues(() => shown(snapshot.value, "overlay", "unitPreference")
  ? teams.value.flatMap(group => group.players.map(p => p.id)) : [], commands.unitPreferences);
const playerRatings = usePlayerRatings("overlay", () => teams.value.flatMap(group => group.players.map(p => p.id)),
  // 评级用到生涯统计：名单上的资料陆续取回后重算。
  () => current.value?.players.map(p => p.profileFetchedAt ?? 0).join(","));

/**
 * 收起时的双色计量条：按 ELO 的期望得分公式，由两队均分差算出左边一队的胜率，
 * E = 1 / (1 + 10^((右 − 左) / 400))。均分只算有 ELO 的玩家。
 */
const meter = computed(() => {
  if (!current.value?.rosterKnown) return null;
  const [left, right] = teams.value.filter(g => g.key !== "spectators");
  if (!left || !right) return null;
  const a = left.averageValue;
  const b = right.averageValue;
  if (a == null || b == null) return { left, right, share: 0.5, known: false, title: "" };
  const share = 1 / (1 + 10 ** ((b - a) / 400));
  const diff = Math.round(a - b);
  const title = [
    `${left.title}胜率 ${percent(share)}，${right.title}胜率 ${percent(1 - share)}（按 ELO 均分差估算）`,
    `均分差 ${diff > 0 ? "+" : ""}${diff}`,
    `有 ELO 的玩家：${left.title} ${left.rated}/${left.count}，${right.title} ${right.rated}/${right.count}`,
  ].join("\n");
  return { left, right, share, known: true, title };
});

/**
 * 展开时胜率不和名单抢时间：等参赛玩家的资料请求都有了结果再从名单下方滑出，
 * 有人迟迟取不到时最多等四秒。一场比赛只滑出一次，之后只更新数字。
 */
const oddsShown = ref(false);
const meterDropping = ref(false);
let oddsFor = "";
let rosterSeenAt: number | null = null;
let dropTimer = 0;
let mounted = false;
watch([current, now, meter], () => {
  const m = current.value;
  const identity = m ? `${m.matchId}:${m.discoveredAt}` : "";
  if (identity !== oddsFor || !m?.rosterKnown) {
    oddsFor = identity;
    rosterSeenAt = null;
    oddsShown.value = false;
  }
  if (!m?.rosterKnown) return;
  rosterSeenAt ??= now.value;
  if (oddsShown.value || !meter.value?.known) return;
  const waiting = m.players.some(p => p.team !== "spectators" && (p.fetch.state === "queued" || p.fetch.state === "fetching"));
  if (waiting && now.value - rosterSeenAt < 4000) return;
  oddsShown.value = true;
  // 应用启动时比赛已在进行：直接显示，不补播滑出。
  if (mounted && expanded.value) {
    meterDropping.value = true;
    clearTimeout(dropTimer);
    dropTimer = window.setTimeout(() => { meterDropping.value = false; }, 900);
  }
}, { immediate: true });
/** 滑出前计量条停在正中，出现时再滑向实际胜率。 */
const barShare = computed(() => meter.value && (oddsShown.value || !expanded.value) ? meter.value.share : 0.5);

// 对局进行中读到计分 HUD 时，战况条顶替胜率条；HUD 消失后换回来。
const battle = useBattle();
const mapBriefHudActive = computed(() => !!replay.value
  || current.value?.phase === "deployment" || current.value?.phase === "inBattle");
const mapBriefLayout = computed(() => inferLiveMapLayout(snapshot.value));
// 收起的过程中仍要有内容可画，所以留着最后一次的读数。
const lastBattle = ref<BattleStatus | null>(null);
watch(battle, (status) => { if (status) lastBattle.value = status; }, { immediate: true });
/**
 * 开局：整个部署期，加开战后的头一分钟。胜率条和核弹预警在这段时间里显示，之后收起。
 * 开战后的时间以计分栏为准（整场 45 分钟倒数），读不到计分栏时用日志推算的开战时刻。
 */
const OPENING_SECS = 60;
const opening = computed(() => {
  const m = current.value;
  if (!m || m.phase === "ended") return false;
  if (m.phase === "deployment") return true;
  if (battle.value) return battle.value.remaining >= 45 * 60 - OPENING_SECS;
  return m.phase === "inBattle" && (elapsed.value == null || elapsed.value <= OPENING_SECS * 1000);
});
// 读到计分栏之后战况顶替胜率条；开局这一段两样都留着。
const meterVisible = computed(() => (!battle.value || opening.value) && (!expanded.value || oddsShown.value));
const floatingAlerts = computed(() => battle.value?.alerts ?? []);

// 顶部原版 HUD 覆盖模式：按 622×115 基准帧自适应等比缩放以完整覆盖原版顶部计分栏，背景自动 100% 不透明，不锁死位置。
const BASE_COVER_WIDTH = 622;
const cover = ref<HudCover>({ active: false, width: 0, height: 0 });
const hudCover = computed(() => cover.value.active && appearance.value.coverTopHud && battle.value != null);
const hudZoom = computed(() => (hudCover.value && cover.value.width > 0
  ? cover.value.width / BASE_COVER_WIDTH
  : appearance.value.scale));
watch([hudCover, hudZoom], async () => { await nextTick(); relayout(); });

// 空军计时：部署阶段和对局中显示。内容和计时都由外壳给出。
const airStatus = useAir();
const air = computed(() => appearance.value.airPredictionEnabled ? airStatus.value : null);

// L1 己方 HUD 战场副官：显式开关控制，顶栏下方极薄半透明单行指令条（全穿透、绝不抢焦点、低置信静默）
const adjutantEngine = new AdjutantEngine();
const adjutantDirective = ref<AdjutantDirective | null>(null);
let lastAdjutantAudioId = 0;
let adjutantAudioCtx: AudioContext | null = null;
let prevMatchPhase: string | null = null;

function playAdjutantCue(tone: AdjutantTone) {
  try {
    const AudioCtor = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtor) return;
    adjutantAudioCtx ??= new AudioCtor();
    const ctx = adjutantAudioCtx;
    if (ctx.state === "suspended") void ctx.resume();
    const t0 = ctx.currentTime;
    const pulses: [number, number, number][] = tone === "urgent"
      ? [[0, 1080, 0.08], [0.11, 1360, 0.09]]
      : tone === "warn"
        ? [[0, 780, 0.09]]
        : [[0, 620, 0.07]];
    for (const [offset, freq, dur] of pulses) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = tone === "urgent" ? "triangle" : "sine";
      osc.frequency.setValueAtTime(freq, t0 + offset);
      gain.gain.setValueAtTime(0.0001, t0 + offset);
      gain.gain.linearRampToValueAtTime(0.055, t0 + offset + 0.012);
      gain.gain.exponentialRampToValueAtTime(0.0001, t0 + offset + dur);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(t0 + offset);
      osc.stop(t0 + offset + dur + 0.02);
    }
  } catch {
    // 无音频设备或环境不支持 Web Audio 时静默跳过
  }
}

function speakAdjutantCue(text: string) {
  try {
    if (typeof window === "undefined" || !("speechSynthesis" in window)) return;
    const synth = window.speechSynthesis;
    synth.cancel();
    const utt = new SpeechSynthesisUtterance(text);
    utt.lang = "zh-CN";
    utt.rate = 1.15;
    utt.volume = 0.85;
    synth.speak(utt);
  } catch {
    // 语音引擎不可用时静默跳过
  }
}
const airBox = ref<HTMLElement | null>(null);
const tacticalBox = ref<HTMLElement | null>(null);
const drawerBox = ref<HTMLElement | null>(null);

// 局内战术辅助抽屉 + 被动防 SEAD 雷达节拍器 + 手动快捷冷却芯片（100% EAC 安全）
type TacticalDrawer = "unit-lookup" | "map-brief" | "threat-deck";
const activeDrawer = ref<TacticalDrawer | null>(null);
const tacticalBarOpen = ref(false);
const radarPacer = ref(createRadarPacer());
const manualTimers = ref<ManualCooldownTimer[]>([]);
const radarPacerView = computed(() => evaluateRadarPacer(radarPacer.value, now.value));
const tacticalStripShown = computed(() =>
  !hudCover.value || tacticalBarOpen.value || activeDrawer.value != null || radarPacer.value.active || manualTimers.value.length > 0,
);
const hotkeyErrors = computed(() => status.value?.hotkeyErrors ?? []);

function syncInputFocus(drawer: TacticalDrawer | null) {
  // 仅在需要键盘输入的兵种速查抽屉激活时临时请求可逆焦点；关闭抽屉立刻归还焦点给游戏
  void commands.setOverlayInputFocus(drawer === "unit-lookup").catch(() => {});
}
function toggleDrawer(which: TacticalDrawer) {
  activeDrawer.value = activeDrawer.value === which ? null : which;
  syncInputFocus(activeDrawer.value);
}
function closeDrawer() {
  if (activeDrawer.value == null) return;
  activeDrawer.value = null;
  syncInputFocus(null);
}

watch([now, current, battle, airStatus, compliance], () => {
  const m = current.value;
  const nextPhase = m?.phase ?? null;
  if (shouldAutoCollapseOpenerDrawer(prevMatchPhase, nextPhase, activeDrawer.value)) {
    closeDrawer();
  }
  prevMatchPhase = nextPhase;

  const matchKey = m ? `${m.matchId}:${m.discoveredAt}` : null;
  const next = adjutantEngine.evaluate(
    {
      nowMs: now.value,
      enabled: compliance.value.l1OwnHudAdjutant && !replay.value,
      matchPhase: nextPhase,
      battle: battle.value,
      air: airStatus.value,
    },
    matchKey,
  );
  const changed = adjutantDirective.value?.id !== next?.id || (adjutantDirective.value == null) !== (next == null);
  adjutantDirective.value = next;
  if (next && next.id !== lastAdjutantAudioId) {
    lastAdjutantAudioId = next.id;
    if (compliance.value.l1SoundEnabled) playAdjutantCue(next.tone);
    if (compliance.value.l1VoiceEnabled && (next.tone === "urgent" || next.tone === "warn")) {
      speakAdjutantCue(next.voiceText);
    }
  }
  if (changed) {
    void nextTick().then(relayout);
  }
}, { immediate: true });
function handleRadarPacerToggle() {
  radarPacer.value = toggleRadarPacer(radarPacer.value, Date.now());
}
function addQuickTimer(label: string, durationSecs: number) {
  manualTimers.value = [...manualTimers.value, createManualTimer(label, durationSecs, Date.now())];
}
function dismissManualTimer(id: string) {
  manualTimers.value = manualTimers.value.filter(t => t.id !== id);
}

watch(now, (ts) => {
  if (!manualTimers.value.length) return;
  const kept = pruneExpiredTimers(manualTimers.value, ts, 10);
  if (kept.length !== manualTimers.value.length) manualTimers.value = kept;
});
watch([activeDrawer, tacticalBarOpen, () => radarPacer.value.active, () => manualTimers.value.length, () => hotkeyErrors.value.length], async () => {
  await nextTick();
  relayout();
});
const airShown = computed(() => {
  const m = current.value;
  return !!air.value && !!m && m.connection === "connected" && (m.phase === "deployment" || m.phase === "inBattle");
});
watch(airShown, async () => { await nextTick(); reportHotspot(); });

const playerNames = computed(() => {
  const map: Record<number, string> = {};
  for (const p of current.value?.players ?? []) {
    const label = p.name || p.logName;
    if (label) map[p.id] = label;
  }
  return map;
});

// 对手的空军习惯：常带什么飞机、谁可能带核弹。挂在名单里各人的那一行，开局前看。
const airHabits = computed(() => {
  const map: Record<number, { games: number; planes: { name: string; seenGames: number }[]; nuke: { planes: string[]; seenGames: number; totalGames: number } | null }> = {};
  const enemy = air.value?.enemy;
  if (!enemy || !current.value) return map;
  const entry = (id: number) => (map[id] ??= { games: 0, planes: [], nuke: null });
  for (const p of enemy.players ?? []) Object.assign(entry(p.playerId), { games: p.games, planes: p.planes });
  for (const s of enemy.nukeSuspects ?? []) entry(s.playerId).nuke = s;
  return map;
});
function habitTitle(id: number): string {
  const habit = airHabits.value[id];
  if (!habit) return "";
  const lines: string[] = [];
  if (habit.nuke) lines.push(`可能带核弹：${habit.nuke.planes.join(" / ")}（近 ${habit.nuke.totalGames} 场战报里 ${habit.nuke.seenGames} 场带了）`);
  if (habit.planes.length) lines.push(`常带的固定翼（近 ${habit.games} 场 1.3 战报里出现的场数）：${habit.planes.map(p => `${p.name} ${p.seenGames} 场`).join("，")}`);
  return lines.join("\n");
}

// 开局敌方核弹预警：部署期全程加开战后的头一分钟红字闪烁，提醒谁可能带了核弹。
// 情报是开局后才读到的（对手的战报还在补取）：从读到起也闪 25 秒，免得错过。
const nukeAlertUntil = ref(0);
let nukeAlertSig = "";
watch([current, () => air.value?.enemy.nukeSuspects], ([m, suspects]) => {
  if (!m || !suspects?.length) {
    nukeAlertSig = "";
    nukeAlertUntil.value = 0;
    return;
  }
  const sig = `${m.matchId}:${m.discoveredAt}:${suspects.map(s => `${s.playerId}:${s.planes.join(",")}`).join("|")}`;
  if (sig !== nukeAlertSig) {
    nukeAlertSig = sig;
    nukeAlertUntil.value = Date.now() + 25_000;
  }
}, { immediate: true });

function shortNukePlane(name: string) {
  return name
    .replace(/^B-1B\s.+$/, "B-1B")
    .replace(/^B-2\s.+$/, "B-2")
    .replace(/^MiG-31K\s*\(S\)$/, "MiG-31K核");
}

const nukeOpeningAlert = computed(() => {
  const m = current.value;
  const suspects = air.value?.enemy.nukeSuspects ?? [];
  if (!airShown.value || !m || !suspects.length) return null;
  if (!opening.value && now.value >= nukeAlertUntil.value) return null;
  const items = suspects.map(s => {
    const who = playerNames.value[s.playerId] ?? `#${s.playerId}`;
    const carrier = s.planes.map(shortNukePlane).join("/");
    return carrier ? `${who}(${carrier})` : who;
  });
  return `可能带核弹：${items.join(" · ")}`;
});

// 己方战机冷却结束：就绪的那几秒在面板下方浮一行字（同时外壳按提醒设置响一声）。
const readyNotes = computed(() => airShown.value
  ? justReady(air.value?.own ?? [], now.value).map(card => ({ key: card.key, text: `${shortPlane(card.name)} 就绪` }))
  : []);

const emptyText = computed(() => {
  const log = snapshot.value?.log;
  const state = logStatus(log);
  if (state.needsDirectory) return `${state.text} 可在主窗口选择目录。`;
  return log?.ready ? "等待进入对局" : state.text;
});

function playerTitle(p: RosterRow): string {
  const parts: string[] = [];
  if (p.note) parts.push(`备注：${p.note}`);
  if (p.logName && p.logName !== p.name) parts.push(`日志名 ${p.logName}`);
  const e = p.encounters;
  if (e.total > 0) parts.push(`以前同场 ${e.total} 次（队友 ${e.asTeammate}，对手 ${e.asOpponent}）`);
  if (p.profile && !p.profileCurrent) parts.push("资料不是这场比赛取得的");
  const state = fetchText(p.fetch);
  if (state) parts.push(state);
  const result = p.id != null ? ratingResults.value.get(p.id) : null;
  if (result?.oldRating != null && result.newRating != null) parts.push(`赛前 ELO ${rating(result.oldRating)} → 赛后 ${rating(result.newRating)}`);
  return parts.join("\n");
}

// ---------------------------------------------------------------- 操作

async function run(action: () => Promise<void>) {
  failure.value = null;
  try {
    await action();
  } catch (error) {
    failure.value = errorText(error);
  }
}

const toggleAir = async () => {
  await run(() => saveSetting(appearance.value, "ui.overlay", { airMinimized: !appearance.value.airMinimized }));
  // 面板的高度是过渡着变的：等它停下来再报一次可点区域。
  window.setTimeout(reportHotspot, 450);
};
// 对局中的布局：侧栏，或盖住游戏顶部计分栏的横条。设置页最上方是同一个开关。
const toggleLayout = async () => {
  await run(() => saveSetting(appearance.value, "ui.overlay", { coverTopHud: !appearance.value.coverTopHud }));
  window.setTimeout(reportHotspot, 520);
};
const dismissEnemyAir = async (key: string) => {
  await run(() => commands.dismissEnemyAirTimer(key));
  window.setTimeout(reportHotspot, 120);
};
const toggleExpanded = async () => {
  setExpanded(!expanded.value);
  await run(() => saveSetting(appearance.value, "ui.overlay", { expanded: expanded.value }));
  window.setTimeout(reportHotspot, 520);
};

// ---------------------------------------------------------------- 锁定后锁按钮仍可点

// 锁定时窗口整体鼠标穿透。外壳轮询鼠标位置，鼠标落在这里报告的锁按钮上时暂时不穿透，
// 并用事件告诉页面显示悬停样式：恢复穿透后页面收不到鼠标离开，`:hover` 会卡住。
const lockButton = ref<HTMLElement | null>(null);
const lockHot = ref(false);
let lastHotspot = "";

function reportHotspot() {
  const scale = window.devicePixelRatio || 1;
  const physical = (rect: DOMRect) => ({ x: rect.left * scale, y: rect.top * scale, width: rect.width * scale, height: rect.height * scale });
  const rect = lockButton.value?.getBoundingClientRect();
  const hotspot = rect ? physical(rect) : null;
  const extra: { x: number; y: number; width: number; height: number }[] = [];
  const pushEl = (el: Element | null | undefined) => {
    const r = el?.getBoundingClientRect();
    if (r && r.height > 4 && r.width > 4) extra.push(physical(r));
  };
  if (airShown.value) {
    pushEl(airBox.value?.querySelector(".air-toggle"));
    airBox.value?.querySelectorAll(".chip-dismiss").forEach(el => pushEl(el));
  }
  if (hudCover.value) {
    pushEl(panel.value?.querySelector(".cover-air"));
    pushEl(panel.value?.querySelector(".cover-tactical"));
    pushEl(panel.value?.querySelector(".cover-expand"));
  }
  if (tacticalStripShown.value) {
    tacticalBox.value?.querySelectorAll("button").forEach(el => pushEl(el));
  }
  if (radarPacer.value.active) {
    pushEl(panel.value?.querySelector(".radar-pacer-banner"));
  }
  if (activeDrawer.value) {
    pushEl(drawerBox.value);
  }
  if (hotkeyErrors.value.length) {
    pushEl(panel.value?.querySelector(".hotkey-warn-bar"));
  }
  const key = JSON.stringify([hotspot, extra]);
  if (key === lastHotspot) return;
  lastHotspot = key;
  commands.setOverlayHotspot(hotspot, extra).catch(() => {
    lastHotspot = "";
  });
}

watch(locked, async () => {
  lockHot.value = false;
  await nextTick();
  reportHotspot();
});

// ---------------------------------------------------------------- 窗口大小跟随内容

const root = ref<HTMLElement | null>(null);
const panel = ref<HTMLElement | null>(null);
let observer: ResizeObserver | null = null;
let lastSize = "";
const tipTop = ref(0);
let tipBottom = 0;
let tipOpen = false;
let baseScreenTop = 0;
let tipWorkHeight = screen.availHeight;
let fitting = false;
let fitDirty = false;

provide(overlayTooltipKey, {
  bounds() {
    const rect = panel.value!.getBoundingClientRect();
    const monitorTop = (screen as Screen & { availTop?: number }).availTop ?? 0;
    if (!tipOpen) {
      baseScreenTop = window.screenY + rect.top - monitorTop;
      tipWorkHeight = screen.availHeight;
    }
    return { width: rect.width, height: tipWorkHeight, panelTop: rect.top, originTop: rect.top - tipTop.value, panelLeft: rect.left,
      panelHeight: rect.height, screenTop: baseScreenTop };
  },
  fit(top, bottom) {
    tipOpen = true;
    tipTop.value = top;
    tipBottom = bottom;
    void fitWindow();
  },
  release() {
    tipOpen = false;
    tipTop.value = 0;
    tipBottom = 0;
    void fitWindow();
  },
});
let layoutFrame = 0;

const workArea = ref({ width: screen.availWidth, height: screen.availHeight });
function onWindowResize() {
  if (workArea.value.width !== screen.availWidth || workArea.value.height !== screen.availHeight) {
    workArea.value = { width: screen.availWidth, height: screen.availHeight };
  }
  reportHotspot();
}

async function fitWindow() {
  const el = root.value ?? panel.value;
  if (!el || !snapshot.value) return;
  if (fitting) {
    fitDirty = true;
    return;
  }
  const rect = el.getBoundingClientRect();
  const width = Math.ceil(rect.width);
  const height = Math.ceil(rect.height + tipTop.value + tipBottom);
  const inset = tipOpen ? tipTop.value : null;
  const key = `${width}x${height}/${inset}`;
  if (key === lastSize || width === 0 || height === 0) return;
  lastSize = key;
  // 由外壳改大小：开启吸附边缘时要和位置一起算（贴着下边展开时保持贴边）
  fitting = true;
  fitDirty = false;
  try {
    await commands.fitOverlay(width, height, inset);
  } catch {
    lastSize = "";
  } finally {
    fitting = false;
    reportHotspot();
    if (fitDirty) {
      fitDirty = false;
      void fitWindow();
    }
  }
}

function relayout() {
  fitWindow();
  reportHotspot();
}

let unlistenHover: (() => void) | null = null;
let unlistenCover: (() => void) | null = null;
let unlistenAction: (() => void) | null = null;

function onOverlayKeydown(event: KeyboardEvent) {
  if (event.key === "Escape" && activeDrawer.value != null) {
    event.preventDefault();
    closeDrawer();
  }
}

onMounted(async () => {
  mounted = true;
  observer = new ResizeObserver(() => { cancelAnimationFrame(layoutFrame); layoutFrame = requestAnimationFrame(relayout); });
  if (root.value) observer.observe(root.value);
  else if (panel.value) observer.observe(panel.value);
  // 换到缩放比例不同的显示器时 devicePixelRatio 会变
  window.addEventListener("resize", onWindowResize);
  window.addEventListener("keydown", onOverlayKeydown);
  const win = getCurrentWebviewWindow();
  unlistenHover = await win.listen<boolean>("bax://overlay-lock-hover", (event) => {
    lockHot.value = event.payload;
  });
  unlistenCover = await win.listen<HudCover>("bax://overlay-cover", (event) => {
    cover.value = event.payload;
  });
  unlistenAction = await onOverlayAction((action) => {
    if (action === "unit-lookup") toggleDrawer("unit-lookup");
    else if (action === "map-brief") toggleDrawer("map-brief");
    else if (action === "radar-pacer") handleRadarPacerToggle();
  });
  commands.getOverlayCover().then((initial) => {
    cover.value = initial;
  }).catch(() => {});
});
onUnmounted(() => {
  clearTimeout(dropTimer);
  observer?.disconnect();
  cancelAnimationFrame(layoutFrame);
  window.removeEventListener("resize", onWindowResize);
  window.removeEventListener("keydown", onOverlayKeydown);
  syncInputFocus(null);
  unlistenHover?.();
  unlistenCover?.();
  unlistenAction?.();
});
watch(appearance, () => requestAnimationFrame(relayout));
</script>

<template>
  <div
    ref="root"
    class="overlay-root"
    :style="{
      zoom: hudZoom,
      width: (hudCover ? BASE_COVER_WIDTH : Math.min(appearance.width, workArea.width / appearance.scale)) + 'px',
    }"
  >
  <div
    ref="panel"
    class="panel"
    :class="{ unlocked: !locked, 'hud-cover': hudCover, alerting: activeAlert, 'automatic-motion': automaticMotion, 'no-motion': !appearance.animations }"
    :style="{
      '--bax-opacity': hudCover ? 1 : appearance.opacity,
      '--bax-fade-position': `${hudCover ? 0 : appearance.fadePosition * 100}%`,
      '--bax-edge-opacity': hudCover ? 1 : appearance.opacity * appearance.fadeEndOpacity,
      '--bax-cover-height': hudCover && cover.height ? `${cover.height / hudZoom}px` : undefined,
      top: tipTop / hudZoom + 'px',
      maxHeight: workArea.height / hudZoom + 'px',
    }"
    @scroll="reportHotspot"
    @transitionend="reportHotspot"
  >
    <div v-if="hudCover" class="cover-tools">
      <button v-if="airShown" class="cover-air" :class="{ open: !appearance.airMinimized }" :title="appearance.airMinimized ? '展开空军面板' : '收起空军面板'" :aria-expanded="!appearance.airMinimized" @click="toggleAir">空</button>
      <button class="cover-tactical" :class="{ open: tacticalStripShown }" :title="tacticalStripShown ? '收起战术工具条' : '展开战术工具条（查兵/地图/威胁/雷达节拍）'" :aria-expanded="tacticalStripShown" @click="tacticalBarOpen = !tacticalBarOpen">战</button>
      <button class="cover-expand" :title="expanded ? '收起名单' : '展开名单'" :aria-expanded="expanded" @click="toggleExpanded">
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path class="expand-chevron" :class="{ expanded }" d="M3.5 6L8 10.5L12.5 6" />
        </svg>
      </button>
      <button v-if="!locked" :title="appearance.coverTopHud ? '对局中的布局：顶部计分栏。点击改为侧栏' : '对局中的布局：侧栏。点击改为顶部计分栏'" :aria-pressed="appearance.coverTopHud" @click="toggleLayout">
        <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="2.5" y="3" width="11" height="10" rx="1.5" /><path :d="appearance.coverTopHud ? 'M2.5 6.5h11' : 'M9.5 3v10'" /></svg>
      </button>
      <button v-if="!locked" title="打开主窗口" @click="run(commands.openMainWindow)">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 4.5h10M3 8h10M3 11.5h10" /></svg>
      </button>
      <button
        ref="lockButton"
        :class="{ hot: lockHot }"
        :title="locked ? '解锁：可以拖动、点击' : '锁定：鼠标穿透到游戏'"
        @click="run(() => commands.setOverlayLocked(!locked))"
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <rect x="3.5" y="7.25" width="9" height="6.25" rx="1.5" />
          <path :d="locked ? 'M5.5 7.25V5.5a2.5 2.5 0 0 1 5 0v1.75' : 'M5.5 7.25V5.5a2.5 2.5 0 0 1 4.85-.85'" />
        </svg>
      </button>
      <button v-if="!locked" title="隐藏" @click="run(() => commands.setOverlayVisible(false))">
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7" /></svg>
      </button>
    </div>

    <header v-if="!hudCover" :data-tauri-drag-region="locked ? undefined : ''">
      <span class="phase" :class="current?.phase" :data-tauri-drag-region="locked ? undefined : ''">
        {{ replay ? "回放" : current ? phaseNames[current.phase] : "BAAA" }}
      </span>
      <span class="map" :title="displayMap ?? undefined" :data-tauri-drag-region="locked ? undefined : ''">{{ displayMap }}</span>
      <span class="timer num" :class="{ countdown: (elapsed ?? 0) < 0, 'replay-id': !!replay }">{{ replay ? `#${replay.matchId}` : timer }}</span>
      <span class="tools">
        <template v-if="!locked">
          <button :title="expanded ? '收起' : '展开'" :aria-expanded="expanded" @click="toggleExpanded">
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path class="expand-chevron" :class="{ expanded }" d="M3.5 6L8 10.5L12.5 6" />
            </svg>
          </button>
          <button :title="appearance.coverTopHud ? '对局中的布局：顶部计分栏。点击改为侧栏' : '对局中的布局：侧栏。点击改为顶部计分栏'" :aria-pressed="appearance.coverTopHud" @click="toggleLayout">
            <svg viewBox="0 0 16 16" aria-hidden="true"><rect x="2.5" y="3" width="11" height="10" rx="1.5" /><path :d="appearance.coverTopHud ? 'M2.5 6.5h11' : 'M9.5 3v10'" /></svg>
          </button>
          <button title="打开主窗口" @click="run(commands.openMainWindow)">
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 4.5h10M3 8h10M3 11.5h10" /></svg>
          </button>
        </template>
        <button
          ref="lockButton"
          :class="{ hot: lockHot }"
          :title="locked ? '解锁：可以拖动、点击' : '锁定：鼠标穿透到游戏'"
          @click="run(() => commands.setOverlayLocked(!locked))"
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <rect x="3.5" y="7.25" width="9" height="6.25" rx="1.5" />
            <path :d="locked ? 'M5.5 7.25V5.5a2.5 2.5 0 0 1 5 0v1.75' : 'M5.5 7.25V5.5a2.5 2.5 0 0 1 4.85-.85'" />
          </svg>
        </button>
        <button v-if="!locked" title="隐藏" @click="run(() => commands.setOverlayVisible(false))">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 4.5l7 7M11.5 4.5l-7 7" /></svg>
        </button>
      </span>
    </header>
    <div v-if="current && !hudCover" class="match-context" role="status">{{ rosterSummary(current, result) || waitingSummary(current) }}</div>

    <div v-if="hudCover" class="cover-body" :data-tauri-drag-region="locked ? undefined : ''">
      <BattleStrip v-if="lastBattle" :status="lastBattle" :animations="appearance.animations" compact :draggable="!locked" />
      <div ref="airBox" class="reveal air-reveal" :class="{ visible: airShown && !appearance.airMinimized }" :aria-hidden="!airShown || appearance.airMinimized" :inert="!airShown || appearance.airMinimized"><div class="reveal-content">
        <AirPanel v-if="air" :air="air" :minimized="appearance.airMinimized" compact :draggable="!locked" @toggle="toggleAir" @dismiss="dismissEnemyAir" />
      </div></div>
    </div>

    <div v-if="activeAlert" class="alert">⏰ {{ activeAlert.label }}</div>
    <div v-else-if="!hudCover && nextReminder && current?.phase !== 'ended'" class="next">
      {{ nextReminder.label }} · 还有 <span class="num">{{ mmss(nextReminder.inMs) }}</span>
    </div>

    <ReplayRoster v-if="replay" :replay="replay" :report="result" :self-id="snapshot?.selfId ?? null" :expanded="expanded"
      @player="id => run(() => commands.openBatracePlayer(id))" />
    <template v-else-if="current">
      <div class="reveal roster-reveal" :class="{ visible: expanded }" :aria-hidden="!expanded" :inert="!expanded"><div class="reveal-content">
      <div v-if="current.phase === 'ended'" class="result-summary" role="status">
        <template v-if="selfDelta != null"><span>本场 ELO</span><AnimatedNumber :key="current.matchId" class="result-delta" :class="{ gain: selfDelta > 0, loss: selfDelta < 0 }" :value="selfDelta" signed :enabled="appearance.animations" /><span class="result-total">{{ rating(selfResult?.oldRating) }} → {{ rating(selfResult?.newRating) }}</span></template>
        <span v-else class="next">{{ result ? '本场没有 ELO 变化数据' : '比赛已结束 · 等待加分数据' }}</span>
      </div>
      <TransitionGroup ref="roster" tag="ul" name="row" class="roster" :style="{ '--n': items.length }">
        <li
          v-for="(item, index) in items"
          :key="item.key"
          :data-key="item.key"
          class="row"
          :class="[item.kind, item.tone, item.kind === 'player' && item.player ? { self: item.player.isSelf, stale: item.player.profile && !item.player.profileCurrent } : null]"
          :style="{ '--d': `${staggers.get(item.key) ?? 0}ms`, '--i': index }"
          :title="item.kind === 'player' && item.player ? playerTitle(item.player) : undefined"
        ><div class="row-clip">
          <div v-if="item.kind === 'head'" class="row-body team-head">
            <span class="team-title">{{ item.group.title }}</span>
            <span v-if="current.rosterKnown && item.group.key !== 'spectators'" class="team-avg num">{{ current.phase === 'ended' ? '赛前均分' : '均分' }} <AnimatedNumber :value="item.group.averageValue" :enabled="appearance.animations" /></span>
            <span class="team-count num">{{ item.count }} 人</span>
          </div>
          <div v-else class="row-body player">
            <span class="stats">
              <Transition name="sweep" appear appear-active-class="sweep-enter-active sweep-appear">
                <span v-if="item.player && statsReady(item.player)" class="stats-in">
                  <AnimatedNumber class="elo" :value="beforeRating(item.player)" :enabled="appearance.animations" />
                  <AnimatedNumber v-if="deltaFor(item.player.id) != null" class="rating-delta" :class="{ gain: deltaFor(item.player.id)! > 0, loss: deltaFor(item.player.id)! < 0 }" :value="deltaFor(item.player.id)" signed :enabled="appearance.animations" />
                  <span v-else class="lv num">{{ item.player.displayLevel != null ? `Lv${item.player.displayLevel}` : "" }}</span>
                  <span class="wr num">{{ percent(item.player.profile?.ranked?.winRate) }}</span>
                  <span class="met num">{{ overlayEncounters(item.player.encounters.total) }}</span>
                </span>
              </Transition>
            </span>
            <span class="name">
              <span class="name-line">
                <template v-if="item.player">
                  <PlayerNameHover :id="item.player.id" :name="item.name" :profile="item.player.profile" :row="item.player"
                    :card-preference="preferencePlace === 'hover' ? preferences[item.player.id] : undefined"
                    :card-rating="playerDisplay.overlay === 'compact' ? playerRatings[item.player.id] : undefined" v-slot="{ bind }">
                    <a v-bind="bind" class="nickname" :href="`https://dash.batrace.top/player/${item.player.id}`" target="_blank" rel="noopener noreferrer" title="" @click.prevent="run(() => commands.openBatracePlayer(item.player!.id))">{{ item.name }}</a>
                  </PlayerNameHover>
                  <UnitPreferenceBadge v-if="preferencePlace === 'row'" :preference="preferences[item.player.id]" />
                  <PlayerBadges page="overlay" :row="item.player" />
                  <PlayerRatingBadge compact :grade-only="playerDisplay.overlay === 'compact'" :rating="playerRatings[item.player.id]" />
                </template>
                <template v-else>
                  <span class="nickname">{{ item.name }}</span>
                  <small v-if="item.pending" class="pending-status">{{ pendingLabels[item.pending] }}</small>
                </template>
              </span>
              <template v-if="item.player">
                <span v-if="item.player.note" class="note" :title="item.player.note">{{ item.player.note }}</span>
                <span v-if="airHabits[item.player.id]" class="air-habit" :title="habitTitle(item.player.id)">
                  <span v-if="airHabits[item.player.id].nuke" class="habit-nuke">☢ 可能带核 {{ airHabits[item.player.id].nuke!.planes.map(shortPlane).join("/") }}<small class="num">{{ airHabits[item.player.id].nuke!.seenGames }}/{{ airHabits[item.player.id].nuke!.totalGames }}</small></span>
                  <span v-if="airHabits[item.player.id].planes.length" class="habit-planes"><span class="habit-k">常带</span><template v-for="plane in airHabits[item.player.id].planes" :key="plane.name"><span class="habit-plane">{{ shortPlane(plane.name) }}<small class="num">{{ plane.seenGames }}/{{ airHabits[item.player.id].games }}</small></span></template></span>
                </span>
              </template>
            </span>
            <span
              v-if="item.player && item.player.fetch.state !== 'idle'"
              class="fetch"
              :class="item.player.fetch.state"
              :title="fetchText(item.player.fetch)"
            >
              {{ item.player.fetch.state === "failed" ? "!" : "…" }}
            </span>
          </div>
        </div></li>
      </TransitionGroup>
      </div></div>
      <div v-if="meter" class="reveal meter-reveal" :class="{ visible: meterVisible, dropping: meterDropping }" :aria-hidden="!meterVisible" :inert="!meterVisible"><div class="reveal-content">
      <section class="meter" :title="meter.title">
        <div class="meter-head">
          <span class="side" :class="meter.left.tone">
            <span class="side-title">{{ meter.left.title }}</span>
            <AnimatedNumber class="side-avg" :value="meter.left.averageValue" :enabled="appearance.animations" />
          </span>
          <span v-if="meter.known" class="odds num">
            <span :class="meter.left.tone"><AnimatedNumber :key="`l${oddsShown}`" :value="meter.share * 100" :enabled="appearance.animations" />%</span>
            <span class="odds-label">胜率</span>
            <span :class="meter.right.tone"><AnimatedNumber :key="`r${oddsShown}`" :value="100 - Math.round(meter.share * 100)" :enabled="appearance.animations" />%</span>
          </span>
          <span v-else class="odds odds-label">等待资料</span>
          <span class="side" :class="meter.right.tone">
            <AnimatedNumber class="side-avg" :value="meter.right.averageValue" :enabled="appearance.animations" />
            <span class="side-title">{{ meter.right.title }}</span>
          </span>
        </div>
        <div class="bar" :class="{ unknown: !meter.known }">
          <span class="fill" :class="meter.left.tone" :style="{ width: `${barShare * 100}%` }" />
          <span class="fill" :class="meter.right.tone" />
        </div>
      </section>
      </div></div>

    </template>
    <div v-else-if="!battle" class="empty">{{ emptyText }}</div>

    <div v-if="!hudCover" class="reveal battle-reveal" :class="{ visible: battle != null }" :aria-hidden="battle == null" :inert="battle == null"><div class="reveal-content">
      <BattleStrip v-if="lastBattle" :status="lastBattle" :animations="appearance.animations" />
    </div></div>

    <div v-if="!hudCover" ref="airBox" class="reveal air-reveal" :class="{ visible: airShown }" :aria-hidden="!airShown" :inert="!airShown"><div class="reveal-content">
      <AirPanel v-if="air" :air="air" :minimized="appearance.airMinimized" @toggle="toggleAir" @dismiss="dismissEnemyAir" />
    </div></div>

    <div v-if="tacticalStripShown" ref="tacticalBox" class="tactical-strip">
      <button type="button" class="tac-chip" :class="{ active: activeDrawer === 'unit-lookup' }" title="1.3.0 兵种光学/互见速查（Ctrl+Alt+U）" @click="toggleDrawer('unit-lookup')">查兵</button>
      <button type="button" class="tac-chip" :class="{ active: activeDrawer === 'map-brief' }" title="地图点位与边缘 ETA 速查（Ctrl+Alt+M）" @click="toggleDrawer('map-brief')">地图</button>
      <button type="button" class="tac-chip" :class="{ active: activeDrawer === 'threat-deck' }" title="敌方专精威胁与己方全 7 类卡组冷却" @click="toggleDrawer('threat-deck')">威胁/卡组</button>
      <button type="button" class="tac-chip" :class="{ active: radarPacer.active, warn: radarPacerView.stage === 'warn', urgent: radarPacerView.stage === 'urgent' }" title="被动防 SEAD 雷达节拍器（Ctrl+Alt+R，仅视觉脉冲，零按键注入）" @click="handleRadarPacerToggle">
        {{ radarPacer.active ? `雷达 ${radarPacerView.elapsedSecs}s` : '雷达节拍' }}
      </button>
      <button
        v-for="preset in TACTICAL_TIMER_PRESETS.slice(0, 2)"
        :key="preset.key"
        type="button"
        class="tac-chip subtle"
        :title="`启动手动战术倒计时：${preset.label}（${preset.durationSecs}秒）`"
        @click="addQuickTimer(preset.label, preset.durationSecs)"
      >+{{ preset.shortLabel }}</button>
      <button
        v-for="t in manualTimers"
        :key="t.id"
        type="button"
        class="tac-chip timer-live num"
        :class="{ done: isManualTimerDone(t, now) }"
        title="点击清除该手动倒计时"
        @click="dismissManualTimer(t.id)"
      >{{ t.label }} {{ isManualTimerDone(t, now) ? '已到' : `${manualTimerRemainingSecs(t, now)}s` }} ×</button>
    </div>

    <button
      v-if="hotkeyErrors.length"
      type="button"
      class="hotkey-warn-bar"
      :title="hotkeyErrors.join('\n')"
      @click="run(commands.openMainWindow)"
    >
      ⚠ {{ hotkeyErrors.length }} 项快捷键注册冲突（点此打开主窗口修改）
    </button>

    <div
      v-if="radarPacer.active"
      class="radar-pacer-banner"
      :class="radarPacerView.stage"
      role="status"
      title="点击关闭防 SEAD 雷达节拍器（快捷键 Ctrl+Alt+R）"
      @click="handleRadarPacerToggle"
    >
      <span class="pacer-dot" />
      <span class="pacer-msg num">{{ radarPacerView.message }}</span>
    </div>

    <div v-if="activeDrawer" ref="drawerBox" class="tactical-drawer" @scroll="reportHotspot">
      <div class="drawer-head">
        <strong>
          {{ activeDrawer === 'unit-lookup' ? '兵种光学 / 互见速查 (Esc 关闭)' : activeDrawer === 'map-brief' ? '地图战术速查 (Esc 关闭)' : '敌方专精威胁 & 己方卡组 (Esc 关闭)' }}
        </strong>
        <button type="button" class="drawer-close" title="关闭战术抽屉 (Esc)" @click="closeDrawer">×</button>
      </div>
      <UnitLookupPanel v-if="activeDrawer === 'unit-lookup'" compact autofocus @request-focus="syncInputFocus('unit-lookup')" />
      <MapBriefCard v-else-if="activeDrawer === 'map-brief'" :key="replay ? `replay-${replay.matchId}` : current?.matchId"
        :map-name="displayMap" :self-team="displaySelfTeam" :hud-active="mapBriefHudActive" :live-layout="mapBriefLayout"
        :battle="mapBriefHudActive ? battle : null" compact />
      <ThreatDeckCard v-else-if="activeDrawer === 'threat-deck'" :match="current" compact />
    </div>

    <div v-if="failure || reportFailure" class="failure">{{ failure || reportFailure }}</div>
  </div>

  <!-- L1 己方 HUD 战场副官：顶栏下方极薄半透明单行指令条（100% 鼠标穿透、不抢焦点、低置信自动静默） -->
  <div v-if="adjutantDirective" class="adjutant-strip" :class="adjutantDirective.tone" role="status" aria-live="polite">
    <span class="adjutant-pill">副官</span>
    <span class="adjutant-text">{{ adjutantDirective.text }}</span>
  </div>

  <!-- 开局核弹预警 + 阶段末尾提醒直接浮在黑框下方完全透明区：无底框、纯红闪烁、不发光、熄灭完全透明。
       己方战机就绪的浮字也在这里：己方颜色，带深色描边，闪三下后常亮到消失。 -->
  <div v-if="nukeOpeningAlert || floatingAlerts.length || readyNotes.length" class="floating-alerts" aria-live="polite">
    <span v-for="note in readyNotes" :key="note.key" class="ready-note">{{ note.text }}</span>
    <span v-if="nukeOpeningAlert" class="floating-alert nuke-alert">{{ nukeOpeningAlert }}</span>
    <span v-for="alert in floatingAlerts" :key="alert" class="floating-alert">{{ alertText[alert] }}</span>
  </div>
  </div>
</template>

<style scoped>
.overlay-root {
  background: transparent;
  display: flex;
  flex-direction: column;
}
.adjutant-strip {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  margin-top: 3px;
  padding: 2px 9px;
  border-radius: var(--bax-radius-xs);
  border-left: 3px solid var(--bax-accent);
  background: rgb(14 18 24 / 0.72);
  color: var(--bax-fg);
  font-size: 11px;
  font-weight: 600;
  line-height: 1.35;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  pointer-events: none;
  user-select: none;
}
.adjutant-strip.urgent { border-left-color: var(--bax-bad); background: rgb(38 14 16 / 0.82); }
.adjutant-strip.warn { border-left-color: var(--bax-warn); background: rgb(34 26 12 / 0.8); }
.adjutant-strip.good { border-left-color: var(--bax-good); }
.adjutant-pill {
  padding: 0 4px;
  border-radius: 2px;
  background: color-mix(in srgb, var(--bax-accent) 28%, transparent);
  color: var(--bax-fg);
  font-size: 10px;
  font-weight: 700;
  flex-shrink: 0;
}
.adjutant-strip.urgent .adjutant-pill { background: color-mix(in srgb, var(--bax-bad) 42%, transparent); }
.adjutant-strip.warn .adjutant-pill { background: color-mix(in srgb, var(--bax-warn) 38%, transparent); }
.adjutant-text { overflow: hidden; text-overflow: ellipsis; }
.floating-alerts {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 3px 16px;
  padding: 5px 6px 0;
  background: transparent;
  border: none;
  pointer-events: none;
}
.floating-alert {
  font-size: 18px;
  font-weight: 800;
  color: #ff2626;
  text-shadow: none;
  box-shadow: none;
  filter: none;
  line-height: 1.2;
  white-space: nowrap;
  animation: floating-alert-blink 780ms linear infinite;
}
.floating-alert.nuke-alert {
  flex-basis: 100%;
  white-space: normal;
  text-align: center;
}
@keyframes floating-alert-blink {
  0%, 54% { opacity: 1; }
  54.01%, 100% { opacity: 0; }
}
.ready-note {
  font-size: 17px;
  font-weight: 800;
  line-height: 1.2;
  white-space: nowrap;
  color: var(--bax-friend);
  -webkit-text-stroke: 2px rgb(0 0 0 / .85);
  paint-order: stroke fill;
  animation: ready-note-in 1500ms ease-in-out both;
}
@keyframes ready-note-in {
  0% { opacity: 0; transform: translateY(-4px); }
  12%, 28%, 52%, 68%, 100% { opacity: 1; transform: translateY(0); }
  40%, 80% { opacity: .25; }
}
@media (prefers-reduced-motion: reduce) {
  .floating-alert, .ready-note { animation: none; }
}
.match-context { margin-top: 4px; color: var(--bax-muted); font-size: 11px; }
.panel {
  --reveal-duration: 240ms;
  --reveal-easing: cubic-bezier(.16, 1, .3, 1);
  --row-duration: 400ms;
  --sweep-duration: 680ms;
  box-sizing: border-box;
  overflow-y: auto;
  padding: 8px 10px 10px;
  border-radius: var(--bax-radius);
  /* 左缘的不透明度按设置淡出；皮肤可以用 --bax-overlay-fade-depth 只取一部分淡出深度（默认 1，完全按设置） */
  background: linear-gradient(to right, rgb(var(--bax-bg-rgb) / calc(var(--bax-opacity) - (var(--bax-opacity) - var(--bax-edge-opacity)) * var(--bax-overlay-fade-depth))) 0%, rgb(var(--bax-bg-rgb) / var(--bax-opacity)) var(--bax-fade-position));
  /* 渐变铺满边框所在的一圈；默认从内边距开始，透明边框下会平铺出另一端的颜色 */
  background-origin: border-box;
  border: var(--bax-overlay-border);
  font-size: 13px;
  line-height: 1.35;
  position: relative;
}
/* 顶部原版 HUD 覆盖模式：自动 100% 不透明以完整遮盖原版计分栏，仅顶部保留克制的敌我色细边 */
.panel.hud-cover {
  --bax-tools-space: 58px;
  min-height: var(--bax-cover-height, 115px);
  padding: 5px 8px 5px;
  border-radius: 0 0 7px 7px;
  border: 1px solid rgb(255 255 255 / 0.12);
  border-top: 0;
  background: linear-gradient(180deg, rgb(var(--bax-bg-rgb) / 1) 0%, color-mix(in srgb, rgb(var(--bax-bg-rgb)) 92%, #000) 100%);
  box-shadow: 0 4px 14px rgb(0 0 0 / 0.55);
  display: flex;
  flex-direction: column;
  line-height: 1.15;
}
.panel.hud-cover::after {
  content: "";
  position: absolute;
  inset: 0 0 auto;
  height: 2px;
  background: linear-gradient(90deg, var(--bax-friend) 0%, color-mix(in srgb, var(--bax-friend) 35%, transparent) 38%, transparent 50%, color-mix(in srgb, var(--bax-foe) 35%, transparent) 62%, var(--bax-foe) 100%);
  pointer-events: none;
}
.panel.hud-cover.unlocked { --bax-tools-space: 114px; }
.panel.hud-cover .meter { margin-top: 5px; }
.cover-body {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.cover-tools {
  position: absolute;
  top: 3px;
  right: 6px;
  z-index: 4;
  display: flex;
  gap: 2px;
}
.cover-tools button {
  display: grid;
  place-items: center;
  min-width: 18px;
  height: 18px;
  padding: 0 3px;
  border: none;
  border-radius: 3px;
  background: transparent;
  color: rgb(255 255 255 / 0.58);
  font-size: 11px;
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
}
.cover-tools .cover-air.open,
.cover-tools .cover-tactical.open {
  background: color-mix(in srgb, var(--bax-friend) 22%, transparent);
  color: var(--bax-friend);
}
.cover-tools svg {
  width: 12px;
  height: 12px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.7;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.panel.unlocked .cover-tools button:hover,
.cover-tools button.hot {
  background: var(--bax-surface-2);
  color: var(--bax-fg);
}
/* 解锁可拖动时，皮肤可以在面板上沿画一条标记（--bax-overlay-service-mark），绝对定位，不占位置 */
.panel.unlocked::before {
  content: "";
  position: absolute;
  inset: 0 0 auto;
  height: 4px;
  background: var(--bax-overlay-service-mark);
  pointer-events: none;
}
.panel.automatic-motion { --reveal-duration: 720ms; }
.reveal { display: grid; grid-template-rows: 0fr; opacity: 0; transition: grid-template-rows var(--reveal-duration) var(--reveal-easing), opacity var(--reveal-duration) var(--reveal-easing); }
.reveal.visible { grid-template-rows: 1fr; opacity: 1; }
.reveal-content { min-height: 0; overflow: hidden; }
.expand-chevron { transform-origin: center; transition: transform 460ms cubic-bezier(.34, 1.56, .64, 1); }
.expand-chevron.expanded { transform: rotate(180deg); }

/* 收起／展开名单：高度连续变化的同时，各行逐个错开——展开时自上而下从左侧滑入，
   收起时自下而上向左滑出，然后高度才合上；分组标题下的细线随之画出、收回。 */
.panel { --fold-step: 24ms; --fold-row: 380ms; }
.panel.automatic-motion { --fold-step: 34ms; --fold-row: 520ms; }
/* 展开：下沿跟着各行往下走，不是先弹开再填内容。收起：起步慢，让各行先滑出，再合上。 */
.roster-reveal { transition: grid-template-rows 480ms cubic-bezier(.3, .7, .2, 1), opacity 320ms ease-out; }
.roster-reveal:not(.visible) { transition: grid-template-rows 420ms cubic-bezier(.6, 0, .3, 1) 80ms, opacity 300ms ease-in 160ms; }
.panel.automatic-motion .roster-reveal { transition-duration: 760ms, 520ms; }
.panel.automatic-motion .roster-reveal:not(.visible) { transition-duration: 700ms, 480ms; }
.roster-reveal .row-clip {
  transition:
    opacity calc(var(--fold-row) * .8) var(--reveal-easing) calc(var(--i, 0) * var(--fold-step) + 40ms),
    transform var(--fold-row) var(--reveal-easing) calc(var(--i, 0) * var(--fold-step) + 40ms);
}
.roster-reveal:not(.visible) .row-clip {
  opacity: 0;
  transform: translateX(-18px);
  transition-duration: 200ms, 240ms;
  transition-delay: calc((var(--n, 1) - 1 - var(--i, 0)) * 12ms);
}
.roster-reveal .team-head::after {
  transition: transform 520ms var(--reveal-easing) calc(var(--i, 0) * var(--fold-step) + 80ms);
}
.roster-reveal:not(.visible) .team-head::after {
  transform: scaleX(0);
  transition-duration: 200ms;
  transition-delay: 0ms;
}
.result-summary { display: flex; align-items: baseline; gap: 10px; padding-top: 8px; }
.result-delta { font-size: 23px; font-weight: 600; animation: result-arrive 450ms cubic-bezier(.16, 1, .3, 1); }
.result-total { font-size: 11px; color: var(--bax-muted); }
.gain { color: var(--bax-good); }
.loss { color: var(--bax-bad); }
.rating-delta { text-align: right; font-size: 11px; font-weight: 600; }
@keyframes result-arrive { from { transform: translateY(5px); opacity: .4; } to { transform: translateY(0); opacity: 1; } }
.no-motion *, .no-motion { animation: none !important; transition: none !important; }
@media (prefers-reduced-motion: reduce) { .panel, .panel * { animation: none !important; transition-duration: 0s !important; } }

.panel.unlocked {
  border: var(--bax-overlay-unlocked-border);
}

.panel.alerting {
  animation: flash 1s ease-in-out 5;
}

@keyframes flash {
  50% {
    box-shadow: inset 0 0 0 2px var(--bax-warn);
  }
}

header {
  /* 标题行可以有自己的底色与一套文字颜色（皮肤把它做成深色读数条）；默认透明，颜色同全局。
     --bax-overlay-head-bleed 为 1 时铺满到面板边缘，为 0 时保持原来的位置 */
  --bax-fg: var(--bax-overlay-head-fg);
  --bax-muted: var(--bax-overlay-head-muted);
  --bax-surface-2: var(--bax-overlay-head-surface);
  --bax-good: var(--bax-overlay-head-good);
  --bax-warn: var(--bax-overlay-head-warn);
  --bax-overlay-value: var(--bax-overlay-head-value);
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 24px;
  margin: calc(-8px * var(--bax-overlay-head-bleed)) calc(-10px * var(--bax-overlay-head-bleed)) 0;
  padding: calc(6px * var(--bax-overlay-head-bleed)) calc(10px * var(--bax-overlay-head-bleed));
  background: var(--bax-overlay-head-bg);
}

.phase {
  font-size: 11px;
  padding: 1px 6px;
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-muted);
  white-space: nowrap;
}

.phase.inBattle {
  color: var(--bax-good);
}

.phase.deployment {
  color: var(--bax-warn);
}

.map {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--bax-muted);
}

.timer {
  font-size: 18px;
  font-weight: 600;
  font-stretch: var(--bax-display-stretch);
  color: var(--bax-overlay-value);
}

.timer.replay-id { font-size:12px; }
.timer.countdown {
  color: var(--bax-warn);
  font-size: 15px;
}

.tools {
  display: flex;
  gap: 2px;
}

.tools button {
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  padding: 0;
  border: none;
  border-radius: var(--bax-radius-xs);
  background: transparent;
  color: var(--bax-muted);
  cursor: pointer;
}

.tools svg {
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.6;
  stroke-linecap: round;
  stroke-linejoin: round;
}

/* 锁定时页面收不到鼠标离开，悬停样式由外壳的事件驱动（.hot），不用 :hover */
.panel.unlocked .tools button:hover,
.tools button.hot {
  background: var(--bax-surface-2);
  color: var(--bax-fg);
}

/* ---------------------------------------------------------------- 颜色 */

.mine {
  --tone: var(--bax-friend);
}

.enemy {
  --tone: var(--bax-foe);
}

.alpha {
  --tone: var(--bax-alpha);
}

.bravo {
  --tone: var(--bax-bravo);
}

/* ---------------------------------------------------------------- 收起时的计量条 */

.meter {
  margin-top: 8px;
}

.meter-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.side {
  display: flex;
  align-items: baseline;
  gap: 6px;
}

.side-title {
  font-weight: 600;
  color: var(--tone);
}

.side-avg {
  font-size: 15px;
  font-weight: 600;
  color: var(--bax-overlay-value);
}

.odds {
  display: flex;
  align-items: baseline;
  gap: 6px;
  font-weight: 600;
}

.odds .mine,
.odds .enemy,
.odds .alpha,
.odds .bravo {
  color: var(--tone);
}

.odds-label {
  font-size: 11px;
  font-weight: 400;
  color: var(--bax-faint);
}

.bar {
  display: flex;
  gap: 2px;
  height: 6px;
  margin-top: 4px;
}

.bar .fill {
  border-radius: min(3px, var(--bax-radius-xs));
  background: var(--tone);
  transition: width 420ms var(--reveal-easing);
}

.bar .fill:last-child {
  flex: 1;
}

.bar.unknown .fill {
  background: var(--bax-surface-2);
}

.alert {
  margin-top: 6px;
  padding: 4px 8px;
  border-radius: var(--bax-radius-xs);
  background: color-mix(in srgb, var(--bax-warn) 18%, transparent);
  color: var(--bax-warn);
  font-weight: 600;
}

.next {
  margin-top: 4px;
  font-size: 11px;
  color: var(--bax-faint);
}

.team-head {
  display: flex;
  align-items: baseline;
  gap: 8px;
  margin: 8px 0 2px;
  padding-bottom: 2px;
  position: relative;
}
/* 标题下的细线单独画，收起展开时能从左向右画出来 */
.team-head::after {
  content: "";
  position: absolute;
  inset: auto 0 0;
  height: 1px;
  background: linear-gradient(90deg, color-mix(in srgb, var(--tone, var(--bax-border)) 70%, var(--bax-border)), var(--bax-border) 45%);
  transform-origin: left;
}

.team-title {
  font-weight: 600;
  color: var(--tone, var(--bax-fg));
}

.team-avg {
  margin-left: auto;
  color: var(--bax-fg);
}

.team-count {
  color: var(--bax-faint);
  font-size: 11px;
}

.roster {
  list-style: none;
  margin: 0;
  padding: 0;
}

/* 每一行外层是只有一条轨道的网格：进出场时轨道在 0fr 和 1fr 之间过渡，行高连续变化，
   面板和窗口跟着逐帧伸缩。间距写在最里层，外层才能收到零。 */
.row { display: grid; grid-template-rows: 1fr; }
.row-clip { min-height: 0; }
.row-enter-active > .row-clip, .row-leave-active > .row-clip { overflow: hidden; }

.row-body.player {
  display: grid;
  grid-template-columns: 40px 38px 34px 38px minmax(0, 1fr) 12px;
  /* 名字下面可能还有备注、核弹和常带机型几行：数字跟名字那一行对齐，不跟整行的中线对齐 */
  align-items: first baseline;
  gap: 4px;
  padding: 1px 2px;
  border-radius: var(--bax-radius-xs);
}

.row.self .row-body {
  background: var(--bax-self-bg);
  box-shadow: inset 2px 0 0 var(--bax-self-edge);
}
.panel.unlocked .row.player:hover .row-body, .panel.unlocked .row.player:focus-within .row-body { background: var(--bax-row-hover); }

/* 数据条占前四列，沿用行的列宽；资料到达前留空，行高由昵称决定，所以扫出时行不跳动。 */
.stats, .stats-in { display: grid; grid-template-columns: subgrid; align-items: baseline; min-width: 0; }
.stats { grid-column: 1 / span 4; }
.stats-in {
  grid-column: 1 / -1;
  position: relative;
  /* 三倍宽的遮罩，中间一段由实到虚。位置从 100% 移到 0 就是一道向右推进的软边。 */
  mask: linear-gradient(90deg, #000 33.4%, transparent 66.6%) 0 0 / 300% 100% no-repeat;
}
.pending-status { margin-left: 5px; color: var(--bax-muted); font-size: 11px; white-space: nowrap; }

/* ---------------------------------------------------------------- 名单动效 */

/* 行与昵称：高度展开的同时从左侧滑入。同一批新行按 --d 错开。 */
.row-enter-active, .row-leave-active {
  transition: grid-template-rows var(--row-duration) var(--reveal-easing) var(--d, 0ms), opacity 260ms ease-out var(--d, 0ms);
}
.row-enter-active .row-body { transition: transform var(--row-duration) var(--reveal-easing) var(--d, 0ms); }
.row-leave-active { transition-delay: 0ms; }
.row-enter-from, .row-leave-to { grid-template-rows: 0fr; opacity: 0; }
.row-enter-from .row-body { transform: translateX(-22px); }

/* 数据条：资料到达时向右扫出，先快后慢；软边前面带一道队伍颜色的光。 */
.sweep-enter-active { animation: stats-sweep var(--sweep-duration) var(--reveal-easing) both; }
/* 行和数据同时出现时（名单到达、已有本地资料），等行先滑入一点再扫。 */
.sweep-enter-active.sweep-appear { animation-delay: calc(var(--d, 0ms) + 140ms); }
.sweep-enter-active::after {
  content: "";
  position: absolute;
  inset: 1px auto 1px 0;
  width: 34px;
  border-radius: 2px;
  background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--tone, var(--bax-accent)) 75%, transparent) 60%, transparent);
  pointer-events: none;
  animation: stats-glint var(--sweep-duration) var(--reveal-easing) both;
  animation-delay: inherit;
}
@keyframes stats-sweep {
  from { transform: translateX(-24px); opacity: 0; mask-position: 100% 0; }
  30% { opacity: 1; }
  to { transform: translateX(0); opacity: 1; mask-position: 0 0; }
}
@keyframes stats-glint {
  from { transform: translateX(-34px); opacity: 0; }
  20% { opacity: .85; }
  to { transform: translateX(150px); opacity: 0; }
}

/* 胜率：从名单下方滑出，自上而下显影。 */
.meter { mask: linear-gradient(180deg, #000 33.4%, transparent 66.6%) 0 0 / 100% 300% no-repeat; }
.meter-reveal.dropping { --reveal-duration: 620ms; }
.meter-reveal.dropping .meter { animation: meter-drop 620ms var(--reveal-easing) both; }
@keyframes meter-drop {
  from { transform: translateY(-18px); opacity: 0; mask-position: 0 100%; }
  35% { opacity: 1; }
  to { transform: translateY(0); opacity: 1; mask-position: 0 0; }
}

.elo {
  font-weight: 600;
  text-align: right;
}

.elo, .side-avg, .team-avg .num, .rating-delta, .result-delta, .result-total {
  text-shadow: var(--bax-overlay-halo);
}

.row.stale .elo {
  color: var(--bax-muted);
}

.lv,
.wr {
  color: var(--bax-muted);
  font-size: 11px;
  text-align: right;
}

.met {
  margin-inline: 1px;
  white-space: nowrap;
  font-size: 11px;
  color: var(--bax-accent-text);
}

.name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 标签多时换到下一行，不把昵称挤成两三个字；昵称本身太长才省略 */
.name-line { display: flex; flex-wrap: wrap; align-items: center; gap: 1px 2px; }
.nickname, .note { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.nickname { flex: 0 1 auto; max-width: 100%; }
.note {
  display: block;
  color: var(--bax-warn);
  font-size: 11px;
}

/* 对手的空军习惯：名字下面的一小行 */
.air-habit { display: flex; flex-wrap: wrap; align-items: baseline; gap: 0 8px; font-size: 10px; line-height: 1.3; color: var(--bax-muted); }
.air-habit small { margin-left: 2px; font-size: 9px; color: var(--bax-faint); }
.habit-nuke { color: #ff2626; font-weight: 700; }
.habit-nuke small { color: inherit; opacity: .8; }
.habit-planes { display: inline-flex; flex-wrap: wrap; align-items: baseline; gap: 0 6px; min-width: 0; }
.habit-k { color: var(--bax-faint); }

.name a { color: inherit; text-decoration: underline; text-decoration-color: var(--bax-faint); text-underline-offset: 3px; }
.name a:hover { color: var(--bax-accent-text); text-decoration-color: currentColor; }
.name a:focus-visible { outline: 2px solid var(--bax-accent); outline-offset: 2px; border-radius: min(2px, var(--bax-radius-xs)); }

.fetch {
  color: var(--bax-faint);
  font-size: 11px;
}

.fetch.failed {
  color: var(--bax-bad);
  font-weight: 700;
}

.empty {
  margin-top: 6px;
  color: var(--bax-muted);
}

.failure {
  margin-top: 6px;
  font-size: 11px;
  color: var(--bax-bad);
}

.tactical-strip {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  margin-top: 5px;
  padding-top: 4px;
  border-top: 1px solid color-mix(in srgb, var(--bax-border) 70%, transparent);
}
.tac-chip {
  padding: 2px 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: color-mix(in srgb, var(--bax-surface-2) 85%, transparent);
  color: var(--bax-soft);
  font-size: 10px;
  line-height: 1.3;
  cursor: pointer;
  white-space: nowrap;
}
.tac-chip:hover { color: var(--bax-fg); border-color: var(--bax-accent); }
.tac-chip.subtle { opacity: 0.85; }
.tac-chip.active { border-color: var(--bax-accent); color: var(--bax-fg); font-weight: 600; background: color-mix(in srgb, var(--bax-accent) 20%, transparent); }
.tac-chip.warn { border-color: var(--bax-warn); color: var(--bax-warn); background: color-mix(in srgb, var(--bax-warn) 18%, transparent); }
.tac-chip.urgent { border-color: var(--bax-bad); color: var(--bax-bad); background: color-mix(in srgb, var(--bax-bad) 24%, transparent); font-weight: 700; }
.tac-chip.timer-live { border-color: var(--bax-friend); color: var(--bax-fg); }
.tac-chip.timer-live.done { border-color: var(--bax-good); color: var(--bax-good); font-weight: 700; }

.radar-pacer-banner {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 4px;
  padding: 4px 8px;
  border-radius: var(--bax-radius-xs);
  border: 1px solid var(--bax-border);
  background: var(--bax-surface-2);
  font-size: 11px;
  cursor: pointer;
}
.radar-pacer-banner.safe { border-color: var(--bax-good); color: var(--bax-good); }
.radar-pacer-banner.warn { border-color: var(--bax-warn); color: var(--bax-warn); background: color-mix(in srgb, var(--bax-warn) 16%, transparent); }
.radar-pacer-banner.urgent {
  border-color: var(--bax-bad);
  color: var(--bax-bad);
  background: color-mix(in srgb, var(--bax-bad) 22%, transparent);
  font-weight: 700;
  animation: radar-pulse 1s ease-in-out infinite;
}
.pacer-dot { width: 7px; height: 7px; border-radius: 50%; background: currentColor; flex: none; }
@keyframes radar-pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.45; }
}

.tactical-drawer {
  margin-top: 6px;
  padding: 7px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: color-mix(in srgb, var(--bax-surface) 95%, transparent);
  display: grid;
  gap: 6px;
  max-height: min(340px, 42vh);
  overflow-y: auto;
}
.hotkey-warn-bar {
  margin-top: 4px;
  padding: 3px 7px;
  width: 100%;
  text-align: left;
  border: 1px solid color-mix(in srgb, var(--bax-warn) 60%, transparent);
  border-radius: var(--bax-radius-xs);
  background: color-mix(in srgb, var(--bax-warn) 16%, transparent);
  color: var(--bax-warn);
  font-size: 10px;
  cursor: pointer;
}
.hotkey-warn-bar:hover { background: color-mix(in srgb, var(--bax-warn) 26%, transparent); }
.drawer-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  font-size: 11px;
  color: var(--bax-fg);
}
.drawer-close {
  padding: 0 6px;
  border: 1px solid var(--bax-border);
  border-radius: var(--bax-radius-xs);
  background: var(--bax-surface-2);
  color: var(--bax-soft);
  cursor: pointer;
}
.drawer-close:hover { color: var(--bax-fg); border-color: var(--bax-accent); }
</style>
