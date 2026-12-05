// 局内战术节拍器与手动冷却倒计时纯逻辑层（100% EAC 安全：纯被动计时与视觉脉冲，零 SendInput、零键盘钩子）。

export type RadarPacerStage = "idle" | "safe" | "warn" | "urgent";

export interface RadarPacerState {
  active: boolean;
  startedAtMs: number | null;
  warnAfterSecs: number;
  urgentAfterSecs: number;
}

export interface RadarPacerView {
  stage: RadarPacerStage;
  elapsedSecs: number;
  toWarnSecs: number;
  toUrgentSecs: number;
  message: string;
}

export const DEFAULT_RADAR_WARN_SECS = 15;
export const DEFAULT_RADAR_URGENT_SECS = 25;

export function createRadarPacer(
  warnAfterSecs = DEFAULT_RADAR_WARN_SECS,
  urgentAfterSecs = DEFAULT_RADAR_URGENT_SECS,
): RadarPacerState {
  return {
    active: false,
    startedAtMs: null,
    warnAfterSecs,
    urgentAfterSecs,
  };
}

/** 按下 Ctrl+Alt+R 切换被动雷达节拍器开关（不发送任何按键给游戏，仅在本悬浮窗做视觉计时提醒）。 */
export function toggleRadarPacer(state: RadarPacerState, nowMs: number): RadarPacerState {
  if (state.active) {
    return { ...state, active: false, startedAtMs: null };
  }
  return { ...state, active: true, startedAtMs: nowMs };
}

export function restartRadarPacer(state: RadarPacerState, nowMs: number): RadarPacerState {
  return { ...state, active: true, startedAtMs: nowMs };
}

export function evaluateRadarPacer(state: RadarPacerState, nowMs: number): RadarPacerView {
  if (!state.active || state.startedAtMs == null) {
    return {
      stage: "idle",
      elapsedSecs: 0,
      toWarnSecs: state.warnAfterSecs,
      toUrgentSecs: state.urgentAfterSecs,
      message: "雷达静默（按 Ctrl+Alt+R 启动防 SEAD 节拍）",
    };
  }
  const elapsedSecs = Math.max(0, Math.floor((nowMs - state.startedAtMs) / 1000));
  const toWarnSecs = Math.max(0, state.warnAfterSecs - elapsedSecs);
  const toUrgentSecs = Math.max(0, state.urgentAfterSecs - elapsedSecs);
  if (elapsedSecs >= state.urgentAfterSecs) {
    return {
      stage: "urgent",
      elapsedSecs,
      toWarnSecs: 0,
      toUrgentSecs: 0,
      message: `雷达已开 ${elapsedSecs}s — 立即关雷达并移位防 SEAD/反炮！`,
    };
  }
  if (elapsedSecs >= state.warnAfterSecs) {
    return {
      stage: "warn",
      elapsedSecs,
      toWarnSecs: 0,
      toUrgentSecs,
      message: `雷达已开 ${elapsedSecs}s — 建议关雷达/换位（${toUrgentSecs}s 后高危）`,
    };
  }
  return {
    stage: "safe",
    elapsedSecs,
    toWarnSecs,
    toUrgentSecs,
    message: `雷达开机 ${elapsedSecs}s（${toWarnSecs}s 后提示关雷达）`,
  };
}

export interface ManualCooldownTimer {
  id: string;
  label: string;
  durationSecs: number;
  endsAtMs: number;
}

export interface TacticalTimerPreset {
  key: string;
  label: string;
  durationSecs: number;
  shortLabel: string;
}

export const TACTICAL_TIMER_PRESETS: readonly TacticalTimerPreset[] = [
  { key: "counter-battery", label: "反炮移位", shortLabel: "反炮 45s", durationSecs: 45 },
  { key: "sead-window", label: "SEAD 压制窗", shortLabel: "SEAD 60s", durationSecs: 60 },
  { key: "sam-redeploy", label: "防空/补给复归", shortLabel: "防空 120s", durationSecs: 120 },
  { key: "air-wave", label: "敌机波次窗口", shortLabel: "空优 180s", durationSecs: 180 },
];

let timerSeq = 1;

export function createManualTimer(label: string, durationSecs: number, nowMs: number): ManualCooldownTimer {
  const safeSecs = Math.max(5, Math.round(durationSecs));
  return {
    id: `t-${timerSeq++}-${nowMs}`,
    label,
    durationSecs: safeSecs,
    endsAtMs: nowMs + safeSecs * 1000,
  };
}

export function manualTimerRemainingSecs(timer: ManualCooldownTimer, nowMs: number): number {
  return Math.max(0, Math.ceil((timer.endsAtMs - nowMs) / 1000));
}

export function isManualTimerDone(timer: ManualCooldownTimer, nowMs: number): boolean {
  return nowMs >= timer.endsAtMs;
}

/** 清理已到点并停留超过 keepDoneSecs 秒的倒计时，让已到点提示短留几秒后自动收起。 */
export function pruneExpiredTimers(
  timers: readonly ManualCooldownTimer[],
  nowMs: number,
  keepDoneSecs = 10,
): ManualCooldownTimer[] {
  const cutoff = keepDoneSecs * 1000;
  return timers.filter(t => nowMs - t.endsAtMs < cutoff);
}
