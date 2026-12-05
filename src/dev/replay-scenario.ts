// 回放预览用的虚构地图与对局：程序生成的地形、底图、建筑和一场 90 秒循环的 5v5 交战。
// 玩家名、单位编号都是虚构的，只在 dev/replay.html 里使用，不进发布包。

import { CanvasTexture, SRGBColorSpace, Vector3 } from "three";

import type { UnitClass } from "../shared/bindings/UnitClass";
import { modelSpecs, type ModelKind } from "../replay/models";
import type { ZoneOwner, ZoneShape } from "../replay/objectives";
import type { Bounds, BuildingBox } from "../replay/terrain";

export const LOOP_SECONDS = 90;
export const MAP: Bounds = { xmin: 0, xmax: 6000, zmin: 0, zmax: 6000 };

// ---------------------------------------------------------------- 随机数与地形

function rng(seed: number) {
  return () => {
    seed |= 0; seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const RIVER: [number, number][] = [[-100, 3900], [700, 3750], [1500, 3950], [2300, 3700], [3000, 3780], [3700, 3600], [4500, 3820], [5300, 3650], [6100, 3750]];
const ROADS: [number, number][][] = [
  [[3000, 6100], [3050, 5200], [2980, 4400], [3020, 3780], [3000, 3000], [2900, 2200], [3050, 1300], [3000, -100]],
  [[-100, 3050], [1300, 3150], [2200, 3000], [3000, 3000], [3900, 2900], [4700, 2800], [6100, 2700]],
  [[3000, 3000], [3500, 3600], [3400, 4500], [3600, 5400]],
  [[2900, 2200], [2500, 1500], [2000, 1000]],
];

function distToPolyline(x: number, z: number, line: [number, number][]) {
  let best = Infinity;
  for (let i = 0; i + 1 < line.length; i++) {
    const [ax, az] = line[i], [bx, bz] = line[i + 1];
    const dx = bx - ax, dz = bz - az;
    const t = Math.max(0, Math.min(1, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)));
    best = Math.min(best, Math.hypot(x - ax - t * dx, z - az - t * dz));
  }
  return best;
}

export function heightAt(x: number, z: number) {
  const hills = 55 + 38 * Math.sin(x / 820) * Math.cos(z / 1040) + 22 * Math.sin((x + 1.7 * z) / 640) + 16 * Math.cos((x - z) / 410);
  const ridge = 70 * Math.exp(-(((x - 1250) / 520) ** 2) - (((z - 3100) / 900) ** 2));
  const valley = 48 * Math.exp(-((distToPolyline(x, z, RIVER) / 330) ** 2));
  const town = 24 * Math.exp(-(((x - 3000) / 700) ** 2) - (((z - 3000) / 700) ** 2));
  return Math.max(4, hills + ridge - valley - town);
}

/** 1024² 的底图，模拟游戏小地图的明度关系：田地、林地、河流、道路、城镇和跑道。 */
export function mapTexture() {
  const size = 1024, k = size / (MAP.xmax - MAP.xmin);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const g = canvas.getContext("2d")!;
  const r = rng(7);
  g.fillStyle = "#6c7558"; g.fillRect(0, 0, size, size);
  for (let i = 0; i < 260; i++) {
    const l = 92 + r() * 40;
    g.save();
    g.translate(r() * size, r() * size); g.rotate((r() - 0.5) * 0.5);
    g.fillStyle = `rgb(${l + 10},${l + 18},${l - 8})`;
    g.fillRect(-20 - r() * 40, -15 - r() * 30, 40 + r() * 80, 30 + r() * 60);
    g.restore();
  }
  // 林地：成片的小树冠，不是满图的散点
  for (let f = 0; f < 16; f++) {
    const fx = r() * size, fz = r() * size, spread = 30 + r() * 60;
    if (Math.hypot(fx - 512, fz - 512) < 150) continue;
    for (let i = 0; i < 70; i++) {
      const a = r() * Math.PI * 2, d = Math.sqrt(r()) * spread;
      g.fillStyle = `rgba(40,56,38,${0.35 + r() * 0.3})`;
      g.beginPath(); g.arc(fx + Math.cos(a) * d * 1.4, fz + Math.sin(a) * d, 3 + r() * 6, 0, Math.PI * 2); g.fill();
    }
  }
  const stroke = (line: [number, number][], width: number, color: string) => {
    g.strokeStyle = color; g.lineWidth = width; g.lineCap = "round"; g.lineJoin = "round";
    g.beginPath(); line.forEach(([x, z], i) => (i ? g.lineTo(x * k, z * k) : g.moveTo(x * k, z * k))); g.stroke();
  };
  stroke(RIVER, 20, "#1d2c3a");
  stroke(RIVER, 12, "#243a4e");
  for (const road of ROADS) { stroke(road, 6, "#9a9a8e"); stroke(road, 3, "#c8c6b8"); }
  for (const [x, z, rad] of [[3000, 3000, 70], [2500, 1500, 46], [3450, 4550, 40], [4700, 2800, 30]]) {
    g.fillStyle = "rgba(170,170,160,0.28)"; g.beginPath(); g.arc(x * k, z * k, rad, 0, Math.PI * 2); g.fill();
  }
  g.save(); g.translate(4200 * k, 1700 * k); g.rotate(-0.35);
  g.fillStyle = "#b8b8b0"; g.fillRect(-120, -9, 240, 18);
  g.fillStyle = "#dedcd2"; for (let i = -110; i < 110; i += 18) g.fillRect(i, -1, 9, 2);
  g.restore();
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  texture.anisotropy = 4;
  return texture;
}

export function demoBuildings(): BuildingBox[] {
  const r = rng(11), out: BuildingBox[] = [];
  const cluster = (cx: number, cz: number, radius: number, count: number, scale: number) => {
    for (let i = 0; i < count; i++) {
      const a = r() * Math.PI * 2, d = Math.sqrt(r()) * radius;
      const x = cx + Math.cos(a) * d, z = cz + Math.sin(a) * d;
      if (ROADS.some(road => distToPolyline(x, z, road) < 22)) continue;
      out.push({ x, z, w: (14 + r() * 22) * scale, l: (14 + r() * 30) * scale, h: (7 + r() * 14) * scale, yaw: Math.round(r() * 4) * Math.PI / 2 + (r() - 0.5) * 0.2 });
    }
  };
  cluster(3000, 3000, 380, 240, 1);
  cluster(2500, 1500, 260, 90, 0.9);
  cluster(3450, 4550, 230, 70, 0.85);
  cluster(4700, 2800, 160, 30, 0.8);
  for (let i = 0; i < 4; i++) {
    const x = 4200 + Math.cos(-0.35) * (i * 120 - 180) + 90, z = 1700 + Math.sin(-0.35) * (i * 120 - 180) + 160;
    out.push({ x, z, w: 70, l: 52, h: 18, yaw: -0.35 });
  }
  for (let i = 0; i < 140; i++) cluster(r() * 6000, r() * 6000, 40, 3, 0.8);
  return out;
}

export const demoZones: ZoneShape[] = [
  { id: 1, name: "Alpha", outline: rect(1300, 3100, 420, 300, 0.2) },
  { id: 2, name: "Bravo", outline: rect(2500, 1500, 460, 340, -0.15) },
  { id: 3, name: "Charlie", outline: rect(3000, 3000, 620, 520, 0.05) },
  { id: 4, name: "Delta", outline: rect(3450, 4550, 420, 360, 0.3) },
  { id: 5, name: "Echo", outline: circle(4700, 2800, 230) },
];

function rect(cx: number, cz: number, w: number, l: number, yaw: number): [number, number][] {
  const c = Math.cos(yaw), s = Math.sin(yaw);
  return [[-w / 2, -l / 2], [w / 2, -l / 2], [w / 2, l / 2], [-w / 2, l / 2]].map(([x, z]) => [cx + x * c - z * s, cz + x * s + z * c]);
}
function circle(cx: number, cz: number, radius: number): [number, number][] {
  return Array.from({ length: 40 }, (_, i) => [cx + Math.cos(i / 40 * Math.PI * 2) * radius, cz + Math.sin(i / 40 * Math.PI * 2) * radius]);
}

/** 目标区归属变化（时间、目标区、归属），按时间排列。 */
export const demoCaptures: [number, number, ZoneOwner][] = [
  [0, 4, "alpha"], [0, 2, "bravo"],
  [24, 1, "alpha"], [41, 5, "bravo"], [58, 3, "alpha"], [76, 3, "neutral"],
];

// ---------------------------------------------------------------- 玩家与单位

export interface DemoPlayer { id: number; team: number; name: string }

export const demoPlayers: DemoPlayer[] = [
  { id: 1001, team: 0, name: "示例本机" },
  { id: 1002, team: 0, name: "Kestrel" },
  { id: 1003, team: 0, name: "Juniper" },
  { id: 1004, team: 0, name: "Marlow" },
  { id: 1005, team: 0, name: "Quill" },
  { id: 2001, team: 1, name: "Rook" },
  { id: 2002, team: 1, name: "Sable" },
  { id: 2003, team: 1, name: "Tamsin" },
  { id: 2004, team: 1, name: "Vesper" },
  { id: 2005, team: 1, name: "Wren" },
];
export const SELF_ID = 1001;

type Motion =
  | { type: "route"; points: [number, number][]; speed: number; start: number }
  | { type: "orbit"; cx: number; cz: number; radius: number; period: number; phase: number; altitude: number }
  | { type: "pass"; from: [number, number]; to: [number, number]; speed: number; offset: number; altitude: number };

export interface DemoUnit {
  id: number;
  player: number;
  kind: UnitClass;
  /** 画哪个模型；缺省为兵种本身（形态变体只出现在列阵里）。 */
  model?: ModelKind;
  name: string;
  motion: Motion;
  died: number | null;
  /** 开火间隔（秒）与首次开火时间；没有则不开火。 */
  fire: { every: number; from: number } | null;
}

const kindNames: Record<UnitClass, string> = {
  recon: "侦察车", infantry: "步兵班", tank: "主战坦克", ifv: "步战车", transport: "运输车", supply: "补给车",
  airDefense: "防空车", artillery: "自行火炮", helicopter: "武装直升机", jet: "战斗机", other: "指挥所",
};

/** 直线往返航线的圈数：画轨迹时不跨圈连线。其他运动返回 0。 */
export function lapOf(u: DemoUnit, t: number) {
  const m = u.motion;
  if (m.type !== "pass") return 0;
  return Math.floor((t * m.speed + m.offset) / Math.hypot(m.to[0] - m.from[0], m.to[1] - m.from[1]));
}

/** 位置函数：x、z 为场景坐标，y 为离地高度。返回 false 表示该时刻不在场。 */
export function unitAt(u: DemoUnit, t: number, out: Vector3, yawOut?: { yaw: number }) {
  if (t < 0 || (u.died !== null && t >= u.died)) return false;
  const m = u.motion;
  if (m.type === "route") {
    let s = Math.max(0, t - m.start) * m.speed, i = 0;
    for (; i + 1 < m.points.length; i++) {
      const [ax, az] = m.points[i], [bx, bz] = m.points[i + 1];
      const len = Math.hypot(bx - ax, bz - az);
      if (s <= len || i + 2 === m.points.length) {
        const f = Math.min(1, s / len);
        out.set(ax + (bx - ax) * f, 0, az + (bz - az) * f);
        if (yawOut) yawOut.yaw = Math.atan2(bx - ax, bz - az);
        break;
      }
      s -= len;
    }
    if (m.points.length === 1) { out.set(m.points[0][0], 0, m.points[0][1]); if (yawOut) yawOut.yaw = Math.PI; }
  } else if (m.type === "orbit") {
    const a = m.phase + t / m.period * Math.PI * 2;
    out.set(m.cx + Math.cos(a) * m.radius, m.altitude, m.cz + Math.sin(a) * m.radius);
    if (yawOut) yawOut.yaw = Math.atan2(-Math.sin(a), Math.cos(a));
  } else {
    const [ax, az] = m.from, [bx, bz] = m.to, len = Math.hypot(bx - ax, bz - az);
    const s = t * m.speed + m.offset, f = s / len - Math.floor(s / len);
    out.set(ax + (bx - ax) * f, m.altitude, az + (bz - az) * f);
    if (yawOut) yawOut.yaw = Math.atan2(bx - ax, bz - az);
  }
  return true;
}

export function demoUnits(): DemoUnit[] {
  const units: DemoUnit[] = [];
  let serial = 1;
  const add = (player: number, kind: UnitClass, motion: Motion, fire: DemoUnit["fire"] = null) => {
    const id = 150000 + serial * 7;
    units.push({ id, player, kind, name: `${kindNames[kind]} ${String(serial++).padStart(2, "0")}`, motion, died: null, fire });
    return id;
  };
  const group = (player: number, kind: UnitClass, n: number, from: [number, number], to: [number, number], speed: number, start: number, fire: DemoUnit["fire"] = null) => {
    const dx = to[0] - from[0], dz = to[1] - from[1], len = Math.hypot(dx, dz), px = -dz / len, pz = dx / len;
    return Array.from({ length: n }, (_, i) => {
      const o = (i - (n - 1) / 2) * 46, back = (i % 2) * 30;
      return add(player, kind, { type: "route", points: [[from[0] + px * o - dx / len * back, from[1] + pz * o - dz / len * back], [to[0] + px * o, to[1] + pz * o]], speed, start: start + i * 0.6 }, fire);
    });
  };
  const fixed = (player: number, kind: UnitClass, at: [number, number], fire: DemoUnit["fire"] = null) => add(player, kind, { type: "route", points: [at], speed: 0, start: 0 }, fire);
  const orbit = (player: number, cx: number, cz: number, radius: number, period: number, phase: number) => add(player, "helicopter", { type: "orbit", cx, cz, radius, period, phase, altitude: 85 }, { every: 6, from: 20 });
  const pass = (player: number, from: [number, number], to: [number, number], speed: number, offset: number) => add(player, "jet", { type: "pass", from, to, speed, offset, altitude: 340 });

  // Alpha：本机与队友，自南向北推进；Bravo：对手，自北向南。两条战线在镇中心 Charlie 南北相距约 700 米处停下
  const selfTanks = group(1001, "tank", 3, [2950, 4150], [3000, 3330], 8, 0, { every: 5, from: 24 });
  const selfIfv = group(1001, "ifv", 2, [3180, 4250], [3170, 3420], 7, 2, { every: 4, from: 30 });
  group(1001, "infantry", 2, [3080, 3700], [3020, 3260], 2.4, 0);
  group(1001, "recon", 1, [2700, 3900], [2600, 3380], 5, 1);
  group(1001, "supply", 1, [3000, 4500], [3010, 3900], 6, 10);
  orbit(1001, 3300, 3500, 300, 40, 0);
  group(1002, "tank", 2, [1800, 4100], [1600, 3300], 8, 0, { every: 5, from: 26 });
  group(1002, "infantry", 2, [1650, 3700], [1500, 3200], 2.2, 0);
  fixed(1003, "artillery", [2600, 4550], { every: 7, from: 8 });
  fixed(1003, "artillery", [2760, 4600], { every: 7, from: 11 });
  const allyAA = fixed(1003, "airDefense", [2900, 4100]);
  group(1003, "transport", 2, [2200, 4500], [1900, 3800], 8, 4);
  pass(1004, [400, 4300], [5600, 1700], 170, 1500);
  const allyHeli = orbit(1004, 4100, 3700, 300, 34, 2);
  group(1005, "ifv", 2, [4300, 4100], [4300, 3250], 7, 3, { every: 4, from: 32 });
  group(1005, "recon", 1, [4600, 3900], [4600, 3300], 5, 0);
  group(1005, "infantry", 1, [4200, 3600], [4350, 3050], 2.5, 0);

  const enemyTanks = group(2001, "tank", 3, [3050, 1850], [3000, 2660], 8, 0, { every: 5, from: 24 });
  const enemyInf = group(2001, "infantry", 2, [2950, 2200], [3000, 2700], 2.4, 0);
  group(2002, "ifv", 2, [2400, 1800], [2650, 2600], 7, 2, { every: 4, from: 30 });
  const enemyRecon = group(2002, "recon", 1, [2000, 2000], [1700, 2650], 5, 1);
  fixed(2003, "artillery", [3200, 1400], { every: 7, from: 9 });
  fixed(2003, "artillery", [3360, 1450], { every: 7, from: 12 });
  const enemyAA = fixed(2003, "airDefense", [2900, 1900]);
  fixed(2003, "airDefense", [4200, 1900]);
  group(2003, "supply", 1, [3300, 1500], [3100, 2000], 6, 6);
  const enemyHeli = orbit(2004, 2400, 2500, 300, 36, 1);
  orbit(2004, 3900, 2400, 260, 30, 4);
  const enemyJet = pass(2005, [5600, 900], [400, 3900], 185, 300);
  group(2005, "tank", 2, [4500, 1900], [4400, 2650], 8, 1, { every: 5, from: 27 });
  fixed(2005, "other", [3500, 1800]);

  const byId = new Map(units.map(u => [u.id, u]));
  for (const [id, time] of [[enemyRecon[0], 30], [selfTanks[1], 38], [enemyHeli, 47], [enemyTanks[0], 55], [selfIfv[1], 63], [enemyJet, 71], [enemyInf[1], 82]] as const) {
    byId.get(id)!.died = time;
  }
  demoMissiles.length = 0;
  demoMissiles.push(
    { from: allyAA, to: enemyHeli, launch: 43, hit: 47 },
    { from: enemyAA, to: allyHeli, launch: 50, hit: 54.5 },
    { from: selfIfv[0], to: enemyTanks[0], launch: 52.4, hit: 55 },
    { from: allyAA, to: enemyJet, launch: 66, hit: 71 },
  );
  return units;
}

export interface DemoMissile { from: number; to: number; launch: number; hit: number }
export const demoMissiles: DemoMissile[] = [];

// ---------------------------------------------------------------- 压力测试与列阵

const stressKinds: UnitClass[] = ["tank", "tank", "ifv", "ifv", "infantry", "infantry", "infantry", "recon", "transport", "supply", "artillery", "airDefense", "helicopter", "jet", "other"];

/** 随机散布的大量单位，用于检查帧耗时与密集时的可读性。 */
export function stressUnits(count: number): DemoUnit[] {
  const r = rng(count);
  return Array.from({ length: count }, (_, i) => {
    const kind = stressKinds[Math.floor(r() * stressKinds.length)];
    const player = demoPlayers[Math.floor(r() * demoPlayers.length)].id;
    const x = 300 + r() * 5400, z = 300 + r() * 5400;
    const a = r() * Math.PI * 2, d = kind === "jet" ? 9000 : kind === "helicopter" ? 2400 : 600 + r() * 600;
    const motion: Motion = kind === "jet"
      ? { type: "pass", from: [x - Math.cos(a) * d / 2, z - Math.sin(a) * d / 2], to: [x + Math.cos(a) * d / 2, z + Math.sin(a) * d / 2], speed: 170, offset: r() * 9000, altitude: 330 }
      : kind === "helicopter"
        ? { type: "orbit", cx: x, cz: z, radius: 150 + r() * 250, period: 25 + r() * 20, phase: r() * 7, altitude: 80 }
        : { type: "route", points: [[x, z], [x + Math.cos(a) * d, z + Math.sin(a) * d]], speed: 3 + r() * 8, start: r() * 10 };
    return { id: 500000 + i, player, kind, name: `${kindNames[kind]} ${i + 1}`, motion, died: null, fire: kind === "tank" ? { every: 4 + r() * 4, from: r() * 6 } : null };
  });
}

/**
 * 列阵的模型与所属兵种：上下两组，每组十一列；形态变体紧挨着它借用的底盘或同一兵种，方便对比
 * （坦克与侦察坦克、步战与侦察步战和反坦克车、侦察车与徒步侦察、火炮与火箭炮和迫击炮、远程与近程防空、
 * 直升机与武装直升机和旋翼无人机、固定翼与轰炸机和无人机）。
 */
export const lineupKinds: { model: ModelKind; kind: UnitClass }[] = [
  { model: "tank", kind: "tank" }, { model: "reconTank", kind: "recon" },
  { model: "ifv", kind: "ifv" }, { model: "reconIfv", kind: "recon" }, { model: "atgmCarrier", kind: "ifv" },
  { model: "recon", kind: "recon" }, { model: "transport", kind: "transport" }, { model: "supply", kind: "supply" },
  { model: "artillery", kind: "artillery" }, { model: "mlrs", kind: "artillery" }, { model: "mortar", kind: "artillery" }, { model: "tacticalMissile", kind: "artillery" },
  { model: "airDefense", kind: "airDefense" }, { model: "shorad", kind: "airDefense" },
  { model: "helicopter", kind: "helicopter" }, { model: "attackHeli", kind: "helicopter" }, { model: "heavyTransportHeli", kind: "helicopter" }, { model: "tiltrotor", kind: "helicopter" }, { model: "rotorDrone", kind: "recon" },
  { model: "jet", kind: "jet" }, { model: "stealthJet", kind: "jet" }, { model: "attackJet", kind: "jet" }, { model: "bomber", kind: "jet" }, { model: "flyingWing", kind: "jet" },
  { model: "transportPlane", kind: "jet" }, { model: "drone", kind: "recon" },
  { model: "infantry", kind: "infantry" }, { model: "assaultInfantry", kind: "infantry" }, { model: "reconFoot", kind: "recon" },
  { model: "sniperTeam", kind: "recon" }, { model: "manpadsTeam", kind: "infantry" }, { model: "atgmTeam", kind: "infantry" }, { model: "specOps", kind: "infantry" }, { model: "other", kind: "other" },
];
const LINEUP_COLUMNS = 12;
/** 列阵的中心与间距（米）：放在 Delta 区西侧的空地上，三排十二列对比全部 34 种单位轮廓。 */
export const LINEUP = { cx: 2800, cz: 4700, spacing: 56 } as const;
const lineupAltitude: Partial<Record<ModelKind, number>> = {
  helicopter: 40, attackHeli: 40, heavyTransportHeli: 44, tiltrotor: 44, rotorDrone: 25,
  jet: 60, stealthJet: 62, attackJet: 56, bomber: 70, flyingWing: 72, transportPlane: 68, drone: 58,
};

/** 列阵里第 index 个模型、第 row 行（本机、队友、对手）的位置；labelRow 为 true 时给出该组名称标签的位置。 */
export function lineupSlot(index: number, row: number, cx: number, cz: number, spacing: number, labelRow = false): [number, number] {
  const group = Math.floor(index / LINEUP_COLUMNS), col = index % LINEUP_COLUMNS;
  const x = cx + (col - (LINEUP_COLUMNS - 1) / 2) * spacing;
  // 每组三行，两组之间空一行放名称
  const line = group * 4 + (labelRow ? 2 : row) - 3;
  return [x, cz + line * spacing * 1.25 + (labelRow ? spacing * 0.7 : 0)];
}

/** 列阵：每个模型一列，本机、队友、对手各一行，朝向一致，用来对比各模型在地图尺度下的辨识度。 */
export function lineupUnits(cx: number, cz: number, spacing: number): DemoUnit[] {
  const rows = [1001, 1002, 2001];
  return rows.flatMap((player, row) => lineupKinds.map(({ model, kind }, index) => {
    const [x, z] = lineupSlot(index, row, cx, cz, spacing);
    const altitude = lineupAltitude[model];
    return {
      id: 900000 + row * 100 + index,
      player,
      kind,
      model,
      name: modelSpecs[model].label,
      motion: altitude !== undefined
        ? { type: "orbit" as const, cx: x, cz: z, radius: 0.001, period: 1e9, phase: Math.PI, altitude }
        : { type: "route" as const, points: [[x, z + 1], [x, z]] as [number, number][], speed: 0, start: 0 },
      died: null,
      fire: null,
    };
  }));
}
