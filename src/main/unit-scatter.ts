import type { PlayerReport } from "../shared/bindings/PlayerReport";
import type { Team } from "../shared/bindings/Team";
import type { UnitRow } from "../shared/bindings/UnitRow";

export interface ScorePoint {
  cost: number;
  score: number;
  count: number;
  team: Team | "mixed" | null;
  units: Map<string, { playerId: number; player: string; name: string; count: number }>;
}

/** Raw point labels for a log10(1 + value) axis. Always include zero. */
export function scoreLogTicks(maximum: number): number[] {
  const ticks = [0, 1];
  for (let decade = 1; ticks[ticks.length - 1] < maximum; decade *= 10) {
    for (const factor of [5, 10]) {
      ticks.push(factor * decade);
      if (factor * decade >= maximum) break;
    }
  }
  return ticks;
}

/** y = kx in points; the shifted log axes need intermediate vertices to draw the same relation. */
export function returnLine(slope: number, end: number, logarithmic: boolean): number[][] {
  if (!logarithmic) return [[0, 0], [end, slope * end]];
  const segments = 48;
  return Array.from({ length: segments + 1 }, (_, i) => {
    const x = i === segments ? end : Math.expm1(Math.log1p(end) * i / segments);
    return [Math.log10(1 + x), Math.log10(1 + slope * x)];
  });
}

export function unitScatter(players: PlayerReport[], matches: (unit: UnitRow) => boolean, includeRefunded: boolean, showZero: boolean) {
  const points = new Map<string, ScorePoint>();
  let eligible = 0, plotted = 0, excludedZero = 0, totalScore = 0, totalCost = 0;
  for (const player of players) {
    for (const unit of player.units) {
      if (!matches(unit)) continue;
      eligible += unit.count - (includeRefunded ? 0 : unit.refunded);
      for (const sample of unit.scoredDeployments) {
        if (!includeRefunded && sample.refunded) continue;
        if (!showZero && sample.destructionScore === 0) { excludedZero++; continue; }
        if (sample.cost == null) continue;
        const { cost, destructionScore: score } = sample;
        const key = cost + "/" + score;
        let point = points.get(key);
        if (!point) {
          point = { cost, score, count: 0, team: player.team, units: new Map() };
          points.set(key, point);
        }
        if (point.team !== player.team) point.team = "mixed";
        point.count++;
        const model = JSON.stringify([player.id, unit.unitId, unit.unitName]);
        const detail = point.units.get(model);
        if (detail) detail.count++;
        else point.units.set(model, { playerId: player.id, player: player.name ?? `ID ${player.id}`, name: unit.unitName, count: 1 });
        plotted++;
        totalScore += score;
        totalCost += cost;
      }
    }
  }
  return { points: [...points.values()].sort((a,b) => b.score - a.score || a.cost - b.cost),
    eligible, plotted, excludedZero, missing: eligible - plotted - excludedZero, totalScore, totalCost, average: plotted ? totalScore / plotted : null,
    returnRate: totalCost > 0 ? totalScore / totalCost : null };
}
