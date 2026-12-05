// 空军计时的显示换算：一张卡的计时列表 → 芯片上显示什么。
// 计时本身由外壳维护（src-tauri/src/air/tracker.rs），这里只做数据处理，便于单独测试。

/** 离场的原因：被击落、活着返场。 */
export type AirReason = "destroyed" | "returned";

/** 一架（或一张卡的）战机在三种情况下的等待秒数。 */
export interface AirDelays {
  unscathed: number;
  outOfAmmo: number;
  destroyed: number;
}

export interface AirTimer {
  reason: AirReason;
  startedAt: number;
  readyAt: number;
}

/** 倒计时结束后“就绪”提示保留的时间，与外壳清掉这条计时的时间一致 */
export const READY_LINGER_MS = 8000;

export interface ChipState {
  /** 现在能出动的架数 */
  available: number;
  /** 最早就绪的那条还要多少秒；没有在等的为 null */
  nextIn: number | null;
  nextReason: AirReason | null;
  /** 最早那条已经走完的比例，0 到 1 */
  progress: number;
  /** 刚刚有一架就绪 */
  justReady: boolean;
}

/** 一张卡的计时（`timers`）在此刻的显示状态。 */
export function chipState(timers: AirTimer[], copies: number, now: number): ChipState {
  const waiting = timers.filter(t => t.readyAt > now).sort((a, b) => a.readyAt - b.readyAt);
  const next = waiting[0];
  return {
    available: Math.max(0, Math.max(1, copies) - waiting.length),
    nextIn: next ? Math.ceil((next.readyAt - now) / 1000) : null,
    nextReason: next?.reason ?? null,
    progress: next ? Math.min(1, Math.max(0, (now - next.startedAt) / Math.max(1, next.readyAt - next.startedAt))) : 0,
    justReady: timers.some(t => t.readyAt <= now && t.readyAt + READY_LINGER_MS > now),
  };
}

/** 秒数写成 分:秒。 */
export function clock(secs: number): string {
  const whole = Math.max(0, Math.round(secs));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** 芯片和浮字上放不下全名：去掉北约代号之类的后缀。 */
export function shortPlane(name: string): string {
  if (name.startsWith("AV-8B")) return name.includes("Plus") ? "AV-8B+" : "AV-8B NA";
  return name
    .replace(/^(F\/A-18[CD]|F-1[56][A-Z]*|F-22|F-35[AB]|F-117|A-10C|B-1B|B-2|B-52H|EA-6B|L-39|C-17|C-27J|C-130J-30|KC-130J)\s.+$/, "$1")
    .replace(/^MiG-31K\s*\(S\)$/, "MiG-31K核");
}

/** 刚就绪、还在提示期内的计时属于哪些卡：就绪浮字用。 */
export function justReady<T extends { timers: AirTimer[] }>(cards: T[], now: number): T[] {
  return cards.filter(card => card.timers.some(t => t.readyAt <= now && t.readyAt + READY_LINGER_MS > now));
}

/** 芯片上的提示文字：造价、挂载和三个等待时间。 */
export function delayTitle(name: string, delays: AirDelays, extra: { cost?: number; options?: string[] } = {}): string {
  const lines = [extra.cost != null ? `${name} · ${extra.cost} 分` : name];
  if (extra.options?.length) lines.push(extra.options.join(" + "));
  lines.push(`无损返场 ${clock(delays.unscathed)} · 弹药耗尽 ${clock(delays.outOfAmmo)} · 阵亡 ${clock(delays.destroyed)}`);
  lines.push("自动记录：返场按离场时的血量和打空弹药算（上限），被击落按阵亡算");
  return lines.join("\n");
}
