import type { UnitRow } from "../shared/bindings/UnitRow";
import type { UnitMetrics } from "../shared/bindings/UnitMetrics";
import type { ClassShare } from "../shared/bindings/ClassShare";
import type { PlayerReport } from "../shared/bindings/PlayerReport";
import type { Sortie } from "../shared/bindings/Sortie";

type DeploymentUnit = Omit<UnitRow, "scoredDeployments">;
export type DeploymentPlayer = Pick<PlayerReport, "id" | "name" | "team" | "composition"> & { units: DeploymentUnit[] };

export const modelKey = (id: number | null, name: string) => JSON.stringify([id, name]);

/** Merge equipment variants that have the same resolved model name in the treemap. */
export function deploymentModels(units: DeploymentUnit[]) {
  const models = new Map<string, DeploymentUnit>();
  for (const unit of units) {
    const key = modelKey(unit.unitId, unit.unitName);
    const row = models.get(key);
    if (!row) {
      models.set(key, { ...unit, metrics: { ...unit.metrics } });
      continue;
    }
    for (const field of ["count","kills","dead","refunded","damage","deployedScore","lossValue","value","transferred"] as const) {
      row[field] += unit[field];
    }
    for (const field of Object.keys(unit.metrics) as (keyof UnitMetrics)[]) {
      row.metrics[field] += unit.metrics[field];
    }
    if (unit.firstSpawnSecs != null) row.firstSpawnSecs = Math.min(row.firstSpawnSecs ?? Infinity, unit.firstSpawnSecs);
    if (unit.lastSpawnSecs != null) row.lastSpawnSecs = Math.max(row.lastSpawnSecs ?? -Infinity, unit.lastSpawnSecs);
  }
  return models;
}

/** A null interval uses the report aggregates, which also include units without a spawn time. */
export function scopeDeployments(
  players: PlayerReport[],
  sorties: Sortie[] | null,
  matchesUnit: (unit: Pick<UnitRow, "class" | "unitName">) => boolean,
): DeploymentPlayer[] {
  const timed = new Map<number, DeploymentUnit[]>();
  for (const s of sorties ?? []) {
    const units = timed.get(s.player) ?? [];
    units.push({
      unitId: s.unitId, unitName: s.unitName, variantKey: s.variantKey, thumbnail: s.thumbnail,
      class: s.class, count: 1, deployedScore: s.cost, value: s.refunded ? 0 : s.cost,
      lossValue: !s.refunded && s.deathSecs != null ? s.cost : 0,
      refunded: Number(s.refunded), dead: Number(s.deathSecs != null), transferred: Number(s.transferredTo != null),
      firstSpawnSecs: s.spawnSecs, lastSpawnSecs: s.spawnSecs, kills: s.kills, damage: s.damage, metrics: s.metrics,
    });
    timed.set(s.player, units);
  }
  return players.map(player => {
    const units = sorties === null ? player.units.filter(matchesUnit) : timed.get(player.id) ?? [];
    const classes = new Map<UnitRow["class"], ClassShare>();
    for (const unit of units) {
      const share = classes.get(unit.class) ?? { class: unit.class, value: 0, lossValue: 0, count: 0, damage: 0 };
      share.value += unit.deployedScore;
      share.lossValue += unit.lossValue;
      share.count += unit.count;
      share.damage += unit.damage;
      classes.set(unit.class, share);
    }
    return { id: player.id, name: player.name, team: player.team, units, composition: [...classes.values()] };
  });
}
