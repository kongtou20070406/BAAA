// 战况条上的文字。只做文字拼接，不碰界面，便于单独测试。

import type { BattleAlert, BattleSide, BattleStatus } from "./battle";

export const alertText: Record<BattleAlert, string> = {
  getKills: "尽可能获得击杀",
  limitLosses: "控制战损",
  rushZone: "迅速踩点",
  holdZone: "守住点位",
};

const phaseNumerals = ["I", "II", "III"];

export function phaseLabel(phase: number): string {
  return `阶段 ${phaseNumerals[phase - 1] ?? phase}`;
}

export function clock(secs: number): string {
  const whole = Math.max(0, Math.round(secs));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** 占点星数的下一次变化，例如“1:20 后 +1”；本阶段内不变时为空。 */
export function conquestNote(side: BattleSide): string {
  const change = side.conquestChange;
  if (!change) return "";
  const delta = change.stars - side.conquestStars;
  return `${clock(change.secs)} 后 ${delta > 0 ? "+" : "−"}${Math.abs(delta)}`;
}

/** 击杀差离拿下一颗星或打掉对方一颗星还有多远，例如“差 150 得星”。 */
export function killNote(status: BattleStatus): string {
  if (status.killNeed == null) return "";
  return `差 ${status.killNeed} ${status.killLead < 0 && status.enemy.killStars > 0 ? "破星" : "得星"}`;
}

function equivalentUnitLabel(points: number): string {
  const abs = Math.abs(points);
  if (abs < 110) return "≈ 1 支步兵/轻车";
  if (abs < 230) return "≈ 1 辆步战/炮车";
  if (abs < 390) return "≈ 1 辆主战/重防空";
  if (abs < 650) return "≈ 1 架重战机/2 辆重装";
  return `≈ ${Math.max(2, Math.round(abs / 300))} 辆主力重装`;
}

/**
 * 把击杀星余量/缺口换算成直观的兵力换算预算（零新增像素，纯由现有 BattleStatus 派生）。
 * 当已稳拿领先星且有保星余量时提示可承受战损预算；当接近得星/破星时提示还需换掉的敌方兵力。
 */
export function tradeBudgetNote(status: BattleStatus): string {
  if (status.killSpare != null && status.killSpare > 0 && status.own.killStars > 0) {
    return `余量 ${status.killSpare} 分（${equivalentUnitLabel(status.killSpare)}）`;
  }
  if (status.killNeed != null && status.killNeed > 0) {
    const verb = status.killLead < 0 && status.enemy.killStars > 0 ? "破星需换" : "得星需换";
    return `${verb} ${status.killNeed} 分（${equivalentUnitLabel(status.killNeed)}）`;
  }
  return "";
}

export interface PhasePosture {
  label: string;
  tone: "good" | "warn" | "bad";
}

/**
 * 阶段最后 120 秒（alertWindow）星差姿态标签，一眼区分该守分保星还是补点强攻。
 */
export function phasePosture(status: BattleStatus): PhasePosture | null {
  if (!status.alertWindow) return null;
  const ownTotal = status.own.conquestStarsAtEnd + status.own.killStars;
  const enemyTotal = status.enemy.conquestStarsAtEnd + status.enemy.killStars;
  const alerts = new Set(status.alerts);
  const thinSpare = status.killSpare != null && status.killSpare <= 350;
  const closeGain = status.killNeed != null && status.killNeed <= 400;

  if (ownTotal < enemyTotal) {
    if (alerts.has("rushZone") || alerts.has("getKills")) {
      return { label: "强攻夺星", tone: "bad" };
    }
    return { label: "补点抢星", tone: "warn" };
  }
  if (ownTotal > enemyTotal) {
    if (alerts.has("limitLosses") || alerts.has("holdZone") || thinSpare) {
      return { label: "守分防掉星", tone: "warn" };
    }
    return { label: "稳住勿送", tone: "good" };
  }
  if (alerts.has("rushZone") || closeGain) {
    return { label: "补点抢星", tone: "warn" };
  }
  if (alerts.has("limitLosses") || thinSpare) {
    return { label: "守分防掉星", tone: "warn" };
  }
  return { label: "稳住勿送", tone: "good" };
}
