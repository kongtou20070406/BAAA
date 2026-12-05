// 预览页用的虚构回放场景：比赛记录页（dev/main.html?tab=history&localReplay）在没有 Rust 一侧时播放它。
// 地图借用 Airbase 的地图资源；单位、开火、击毁和占领都是编出来的，名字取自虚构名单。

import type { SceneFile } from "../replay";

type Team = "alpha" | "bravo";

const KINDS = [
  { unit: 3, kind: "ifv", name: "BMP-3", type: 4, role: 10 },
  { unit: 9, kind: "tank", name: "T-72B", type: 4, role: 11 },
  { unit: 60, kind: "infantry", name: "Motopekhota", type: 2, role: 30 },
  { unit: 7, kind: "helicopter", name: "Mi-8MTV-5", type: 8, role: 71 },
] as const;

/** 双方基地（Airbase 的场景坐标）和开打的目标区。 */
const BASE: Record<Team, [number, number]> = { alpha: [4300, -2600], bravo: [5000, -6900] };
const FRONT: [number, number][] = [[4516, -4946], [4541, -4158], [5046, -5621], [4032, -5596]];

export function demoSceneFile(match: number, roster: { id: number; name: string; team: Team }[]): SceneFile {
  const units: SceneFile["units"] = [];
  const deaths: SceneFile["deaths"] = [];
  let net = 100;
  roster.forEach((p, i) => {
    const [bx, bz] = BASE[p.team];
    KINDS.forEach((k, j) => {
      const id = net++;
      const [fx, fz] = FRONT[(i + j) % FRONT.length];
      const born = 5 + j * 12 + i * 3;
      const travel = k.type === 8 ? 70 : 160 + j * 25;
      const air = k.type === 8 ? 120 : 0;
      const track: number[] = [];
      for (let s = 0; s <= 40; s++) {
        const f = s / 40, t = born + f * travel;
        const sway = Math.sin(f * Math.PI * 2 + i) * 120;
        track.push(t, bx + (fx - bx) * f + sway, air, bz + (fz - bz) * f + ((j - 1.5) * 60));
      }
      const death = (i + j) % 3 === 0 ? born + travel + 40 + i * 9 : null;
      units.push({ id, player: p.id, unit: k.unit, kind: k.kind, name: k.name, foot: k.type === 2, type: k.type, role: k.role, born, end: null, death, track });
      if (death !== null) deaths.push([death, 0, id]);
    });
  });
  // 击毁者取对方离得最近的在场单位
  for (const d of deaths) {
    const victim = units.find(u => u.id === d[2])!;
    const team = roster.find(p => p.id === victim.player)?.team;
    const killer = units.find(u => roster.find(p => p.id === u.player)?.team !== team && u.born < d[0] && (u.death ?? Infinity) > d[0]);
    d[1] = killer?.id ?? 0;
  }
  deaths.sort((a, b) => a[0] - b[0]);
  const shots: number[][] = [];
  for (const [t, killer, victim] of deaths) {
    if (!killer) continue;
    for (let k = 0; k < 4; k++) shots.push([t - 9 + k * 3, killer, k % 2 ? 2 : 4, victim]);
  }
  shots.sort((a, b) => a[0] - b[0]);
  const alpha = roster.find(p => p.team === "alpha")?.id ?? 0;
  const bravo = roster.find(p => p.team === "bravo")?.id ?? 0;
  return {
    format: 1, match, client: "preview", map: "Airbase", mapName: "Airbase", duration: 420, winner: "alpha",
    players: roster,
    units,
    missiles: [],
    shots,
    ammo: {
      2: { name: "M830A1 HEAT", kind: "shell", trajectory: 10, speed: 550, aoe: 9 },
      4: { name: "155mm HE-RAP", kind: "indirect", trajectory: 20, speed: 405, aoe: 45 },
    },
    deaths,
    control: [
      { t: 150, zone: 99, owner: "alpha", players: [alpha] },
      { t: 190, zone: 32, owner: "bravo", players: [bravo] },
      { t: 300, zone: 31, owner: "alpha", players: [alpha] },
    ],
    zoneCount: 10,
  };
}
