// 一局启用哪些目标区。地图上的目标区比一局里的多，开局按布局（排位，或按双方人数）只启用一部分。
// 不导入运行时模块，单元测试可以直接编译它（tests/replay-zones.test.mjs）。

import type { SceneFile } from "./scene";

export interface MapObjective { uid: number; name: string; outline: [number, number][] }

/**
 * 取包含所有易手记录的布局，优先个数与回放统计一致的，其次排位布局，再次最小的；
 * 都不包含时用排位布局加上记录里出现的。
 */
export function matchZones(info: { objectives: MapObjective[]; layouts: Record<string, number[]> }, control: SceneFile["control"], count?: number | null): NonNullable<SceneFile["zones"]> {
  const used = new Set(control.map(c => c.zone));
  const ranked = info.layouts.matchmaking ?? [];
  const covering = Object.values(info.layouts).filter(l => [...used].every(uid => l.includes(uid)));
  const sized = count ? covering.filter(l => l.length === count) : [];
  const pick = (list: number[][]) => list.find(l => l === ranked) ?? [...list].sort((a, b) => a.length - b.length)[0];
  const chosen = new Set(sized.length ? pick(sized) : covering.length ? pick(covering) : [...ranked, ...used]);
  return info.objectives.filter(o => chosen.has(o.uid)).map(o => ({ uid: o.uid, name: o.name, outline: o.outline }));
}
