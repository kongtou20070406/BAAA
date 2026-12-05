// L1 己方 HUD 战场副官状态机（纯函数/无 DOM 依赖，便于 Node 单元测试）。
// 仅消费己方顶栏计分 HUD（BattleStatus）与右下角己方在场战机油量/返航状态（AirStatus），
// 严格执行：低置信/遮挡（staleSecs > 0）静默、同一时刻至多 1 条最高优先级指令、同类冷却 >= 25 秒。

import type { AirStatus } from "./air";
import { shortPlane } from "./air-timers";
import type { BattleStatus } from "./battle";
import { clock, phasePosture } from "./battle-text";

export type AdjutantCategory = "low_fuel" | "loss_spike" | "phase_posture" | "pre_phase_resupply";
export type AdjutantTone = "urgent" | "warn" | "good" | "info";

export interface AdjutantDirective {
  id: number;
  category: AdjutantCategory;
  priority: number;
  tone: AdjutantTone;
  text: string;
  voiceText: string;
  issuedAt: number;
  expiresAt: number;
}

export interface AdjutantInput {
  nowMs: number;
  enabled: boolean;
  matchPhase: string | null | undefined;
  battle: BattleStatus | null;
  air: AirStatus | null;
}

export const ADJUTANT_MIN_COOLDOWN_MS = 25_000;
const LOSS_WINDOW_MS = 10_000;
const LOSS_SPIKE_THRESHOLD = 220;
const LOW_FUEL_PCT_THRESHOLD = 25;

const COOLDOWN_BY_CATEGORY: Record<AdjutantCategory, number> = {
  low_fuel: 25_000,
  loss_spike: 25_000,
  phase_posture: 35_000,
  pre_phase_resupply: 45_000,
};

const DISPLAY_MS_BY_CATEGORY: Record<AdjutantCategory, number> = {
  low_fuel: 7_500,
  loss_spike: 7_500,
  phase_posture: 6_500,
  pre_phase_resupply: 6_500,
};

/** 战斗正式开打瞬间自动收起部署期展开的战术抽屉（仍可随时按快捷键重呼）。 */
export function shouldAutoCollapseOpenerDrawer(
  prevPhase: string | null | undefined,
  nextPhase: string | null | undefined,
  activeDrawer: string | null,
): boolean {
  return prevPhase === "deployment" && nextPhase === "inBattle" && activeDrawer !== null;
}

interface LossSample {
  at: number;
  phase: number;
  enemyDestroyed: number;
}

export class AdjutantEngine {
  private nextId = 1;
  private active: AdjutantDirective | null = null;
  private lastFired = new Map<AdjutantCategory, number>();
  private lossHistory: LossSample[] = [];
  private lastMatchKey: string | null = null;

  reset(matchKey: string | null = null): void {
    this.active = null;
    this.lastFired.clear();
    this.lossHistory = [];
    this.lastMatchKey = matchKey;
  }

  /** 按当前时刻与己方 HUD 读数评估是否需要发出或维持单行战场副官指令。 */
  evaluate(input: AdjutantInput, matchKey: string | null = null): AdjutantDirective | null {
    if (matchKey !== this.lastMatchKey) {
      this.reset(matchKey);
    }

    const { nowMs, enabled, matchPhase, battle, air } = input;

    // 显式关闭、非对局进行中、或 HUD 被遮挡/推算态（staleSecs > 0）时严格静默，绝不胡报。
    if (!enabled || matchPhase !== "inBattle" || !battle || battle.staleSecs > 0) {
      if (this.active && nowMs >= this.active.expiresAt) {
        this.active = null;
      }
      return null;
    }

    // 维护 10 秒滑窗损失样本（跨阶段清零，避免切阶段重置计分触发误报）
    this.lossHistory = this.lossHistory.filter(
      s => s.phase === battle.phase && nowMs - s.at <= LOSS_WINDOW_MS,
    );
    const tail = this.lossHistory[this.lossHistory.length - 1];
    if (!tail || tail.enemyDestroyed !== battle.enemy.destroyed || nowMs - tail.at >= 500) {
      this.lossHistory.push({
        at: nowMs,
        phase: battle.phase,
        enemyDestroyed: battle.enemy.destroyed,
      });
    }

    // 检查当前在展指令是否过期
    if (this.active && nowMs >= this.active.expiresAt) {
      this.active = null;
    }

    // 按优先级从高到低收集本帧候选触发项（1 最高 -> 4 最低）
    const candidate = this.pickHighestCandidate(nowMs, battle, air);
    if (candidate) {
      const canPreempt = !this.active || candidate.priority < this.active.priority;
      if (canPreempt) {
        const issued: AdjutantDirective = {
          id: this.nextId++,
          category: candidate.category,
          priority: candidate.priority,
          tone: candidate.tone,
          text: candidate.text,
          voiceText: candidate.voiceText,
          issuedAt: nowMs,
          expiresAt: nowMs + DISPLAY_MS_BY_CATEGORY[candidate.category],
        };
        this.active = issued;
        this.lastFired.set(candidate.category, nowMs);
        return issued;
      }
    }

    return this.active;
  }

  private isCooledDown(category: AdjutantCategory, nowMs: number): boolean {
    const prev = this.lastFired.get(category);
    if (prev == null) return true;
    return nowMs - prev >= Math.max(ADJUTANT_MIN_COOLDOWN_MS, COOLDOWN_BY_CATEGORY[category]);
  }

  private pickHighestCandidate(
    nowMs: number,
    battle: BattleStatus,
    air: AirStatus | null,
  ): Omit<AdjutantDirective, "id" | "issuedAt" | "expiresAt"> | null {
    // 优先级 1：在场己方战机剩余油量 < 25% 且尚未返航 -> 紧急返航保机
    if (this.isCooledDown("low_fuel", nowMs) && air?.airborneUnits?.length) {
      const critical = air.airborneUnits
        .filter(u => !u.returning && u.fuelPct < LOW_FUEL_PCT_THRESHOLD)
        .sort((a, b) => a.fuelPct - b.fuelPct)[0];
      if (critical) {
        const name = shortPlane(critical.name);
        return {
          category: "low_fuel",
          priority: 1,
          tone: "urgent",
          text: `⛽ ${name} 剩余油量 ${critical.fuelPct}%，立即返航保机`,
          voiceText: `${name}低油量，立即返航`,
        };
      }
    }

    // 优先级 2：10 秒滑窗异常突损 >= 220 分（扣除同期已被追踪的己方固定翼战机击落造价）
    if (this.isCooledDown("loss_spike", nowMs) && this.lossHistory.length >= 2) {
      const earliest = this.lossHistory[0];
      const rawDelta = Math.max(0, battle.enemy.destroyed - earliest.enemyDestroyed);
      const recentPlaneLossCost = this.recentOwnDestroyedAircraftCost(air, nowMs);
      const groundDelta = Math.max(0, rawDelta - recentPlaneLossCost);
      if (groundDelta >= LOSS_SPIKE_THRESHOLD) {
        return {
          category: "loss_spike",
          priority: 2,
          tone: "warn",
          text: `⚠ 10 秒内突损 ${groundDelta} 分，速查侧翼渗透或后排防空/补给`,
          voiceText: `十秒内突损${groundDelta}分，注意侧翼和后排`,
        };
      }
    }

    // 优先级 3：阶段末 120 秒星差姿态指令（守分防掉星 / 补点抢星 / 强攻夺星）
    if (this.isCooledDown("phase_posture", nowMs) && battle.alertWindow) {
      const posture = phasePosture(battle);
      if (posture) {
        const actionHint = posture.label === "守分防掉星" || posture.label === "稳住勿送"
          ? "残血主力后撤，避免送掉击杀星"
          : posture.label === "强攻夺星"
            ? "集中烟雾与火力猛攻关键点位"
            : "补兵踩点并压低战损抢星";
        const tone: AdjutantTone = posture.tone === "bad"
          ? "urgent"
          : posture.tone === "warn"
            ? "warn"
            : "good";
        return {
          category: "phase_posture",
          priority: 3,
          tone,
          text: `⏱ 阶段终局 ${clock(battle.phaseRemaining)} · ${posture.label}（${actionHint}）`,
          voiceText: `阶段末，${posture.label}`,
        };
      }
    }

    // 优先级 4：距切阶段 45 秒（第 1/2 阶段）提示残血重装回撤补给保分
    if (
      this.isCooledDown("pre_phase_resupply", nowMs)
      && battle.phase < 3
      && battle.phaseRemaining <= 45
      && battle.phaseRemaining > 18
    ) {
      return {
        category: "pre_phase_resupply",
        priority: 4,
        tone: "info",
        text: `🔧 距切阶段不足 ${battle.phaseRemaining}s：残血重装回撤补给保分`,
        voiceText: "即将切阶段，残血重装回撤补给",
      };
    }

    return null;
  }

  private recentOwnDestroyedAircraftCost(air: AirStatus | null, nowMs: number): number {
    if (!air?.own?.length) return 0;
    let sum = 0;
    for (const card of air.own) {
      for (const t of card.timers) {
        if (t.reason === "destroyed" && nowMs >= t.startedAt && nowMs - t.startedAt <= LOSS_WINDOW_MS + 2_000) {
          sum += Math.max(0, card.cost);
        }
      }
    }
    return sum;
  }
}
