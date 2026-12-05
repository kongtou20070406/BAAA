// 地图战术速查卡片纯计算层：读取内置 22 张地图的 map.json、terrain-heights.bin 与 terrain-classes.png，
// 输出排位点位布局、三类地形战术锚点（① 侦察眼位 / ② 反斜面防空补给位 / ③ 路网咽喉伏击位）、
// 同向 2D 简报部署底图网格、点位间机动距离/耗时，以及显式标注「地图边缘估算下界」的各兵种到点下界 ETA。
import bakedAnchors from "./gnn-anchors.json";
import type { Snapshot } from "./bindings/Snapshot";
import type { Team } from "./bindings/Team";

export const TERRAIN_CLASS = {
  open: 1,
  forest: 2,
  built: 3,
  water: 4,
  road: 6,
  runway: 8,
} as const;

export interface MapIndexItem {
  scene: string;
  slug: string;
  size: [number, number];
  terrain: boolean;
  buildings?: boolean;
}

export interface RawMapObjective {
  uid: number;
  name: string;
  outline: [number, number][];
}

export interface RawMapHeights {
  cols: number;
  rows: number;
  step: number;
  origin: [number, number];
  scale: number;
}

export interface RawMapInfo {
  scene: string;
  size: [number, number];
  bounds: { xmin: number; xmax: number; zmin: number; zmax: number };
  objectives: RawMapObjective[];
  layouts?: Record<string, number[]>;
  heights?: RawMapHeights;
}

export interface TerrainCoverGrid {
  pixels: Uint8Array;
  width: number;
  height: number;
  /** 列 = x*a + b，行 = z*c + d（第 0 行为北边 zmin，与游戏战术地图及 3D 回放同向）。 */
  sceneToPixel: [number, number, number, number];
}

export interface EdgeEtaLowerBound {
  /** 与最近地图边界的直线距离（米），不含实际出生线内缩与绕路系数。 */
  edgeDistM: number;
  wheeledSec: number;
  trackedSec: number;
  heliSec: number;
  jetSec: number;
}

export type AnchorKind = "recon" | "sam_supply" | "ambush";
export type PerspectiveSide = Extract<Team, "alpha" | "bravo">;
export type MapBriefLayout = "matchmaking" | `${1 | 2 | 3 | 4 | 5}v${1 | 2 | 3 | 4 | 5}`;

/** Match the native HUD and camera layout in map_assets.rs. */
export function inferLiveMapLayout(snapshot: Pick<Snapshot, "replay" | "current"> | null | undefined): MapBriefLayout {
  const replay = snapshot?.replay;
  const current = snapshot?.current;
  const players = replay ? replay.players
    : current && (current.phase === "deployment" || current.phase === "inBattle")
      && current.rosterKnown && current.mode !== "ranked" ? current.players : [];
  let alpha = 0;
  let bravo = 0;
  for (const { team } of players) {
    if (team === "alpha") alpha++;
    else if (team === "bravo") bravo++;
    else if (team !== "spectators") return "matchmaking";
  }
  return alpha >= 1 && alpha <= 5 && bravo >= 1 && bravo <= 5
    ? `${alpha}v${bravo}` as MapBriefLayout : "matchmaking";
}

export function resolveBriefPerspective(
  selfTeam: Team | null | undefined, manualSide: PerspectiveSide | null, flipped: boolean,
): { perspectiveSide: PerspectiveSide; isEnemy: boolean } {
  const own = selfTeam === "alpha" || selfTeam === "bravo" ? selfTeam : null;
  const base = manualSide ?? own ?? "alpha";
  const opposite = base === "alpha" ? "bravo" : "alpha";
  const perspectiveSide = flipped ? opposite : base;
  return { perspectiveSide, isEnemy: own ? perspectiveSide !== own : flipped };
}

export interface ObjectiveAnchor {
  id: string;
  kind: AnchorKind;
  badge: "①" | "②" | "③" | "侦" | "防";
  label: string;
  objectiveUid: number;
  objectiveName: string;
  x: number;
  z: number;
  /** 相对地图 bounds 的归一化位置 [0..1, 0..1]（左上角为西北，与游戏同向）。 */
  nx: number;
  nz: number;
  distFromObjWu: number;
  elevationM: number | null;
  deltaElevM: number | null;
  coverTag: string;
  rationale: string;
  /** Offline Residual-GATv2 logit for this role and side. */
  priorScore?: number;
}

export interface ObjectiveBrief {
  uid: number;
  name: string;
  cx: number;
  cz: number;
  nx: number;
  nz: number;
  outlineNorm: [number, number][];
  radiusM: number;
  elevationM: number | null;
  relativeElevationM: number | null;
  terrainTag: "高地制高点" | "高坡" | "平地" | "低洼谷地" | "无高程";
  /** 显式下界：按地图边界直线距离与典型速度估算的到达时间下界。 */
  edgeLowerBound: EdgeEtaLowerBound;
  nearestNeighbor: { name: string; distM: number; wheeledSec: number; trackedSec: number } | null;
  anchors: ObjectiveAnchor[];
}

export interface ObjectiveLink {
  from: string;
  to: string;
  distM: number;
  wheeledSec: number;
  trackedSec: number;
}

export interface MiniMapGrid {
  cols: number;
  rows: number;
  /** 归一化高程 0..1（缺失高度场时为 0.5）。 */
  elevNorm: number[];
  /** 单元格主导地表类（0 未知 / 1 平地 / 2 树林 / 3 建筑 / 4 水体 / 6 道路或跑道）。 */
  cover: number[];
}

// Team spawn medians from scripts/bake-gnn-anchors.py, in world coordinates.
const SIDE_SPAWNS: Readonly<Record<string, [[number, number], [number, number]]>> = {
  "airbase": [[1779.7, -5877.3], [7390.5, -4571.35]],
  "airport": [[6373.8, -2491.05], [3035.9, -6830.6]],
  "baltiisk": [[5179.6, -7439.7], [6588.7, -2865.4]],
  "central-village": [[4016.6, -1203.4], [3556.8, -7903.1]],
  "chernyakhovsk": [[6201.2, -545.7], [2807.1, -4349.7]],
  "coal-mountain": [[4804.1, -6904.7], [2937.6, -2097.0]],
  "coast": [[5571.6, -5970.0], [3576.4, -1034.95]],
  "dam": [[5086.5, -869.0], [4332.3, -5776.8]],
  "daugavpils": [[2205.85, -7680.4], [6155.5, -1778.1]],
  "frontiers": [[3418.8, -1602.1], [6305.3, -7298.6]],
  "ignalina-powerplant": [[8323.2, -3213.3], [1559.5, -5396.7]],
  "jelgava": [[1958.15, -6960.65], [6747.75, -7838.9]],
  "kadaga-military-base": [[2338.7, -6693.2], [6594.1, -2808.1]],
  "kaliningrad": [[3810.2, -782.8], [4503.7, -5463.3]],
  "klaipeda": [[2715.7, -2645.6], [9504.3, -4371.0]],
  "narva": [[3146.7, -2724.9], [2989.3, -7961.7]],
  "oil-refinery": [[2401.4, -5848.75], [6908.5, -5686.45]],
  "parnu": [[8631.4, -4497.75], [2944.35, -2771.55]],
  "river": [[5706.4, -1135.1], [2637.9, -7844.0]],
  "ruda": [[1380.2, -2120.1], [7121.1, -2148.8]],
  "suwalki": [[4151.3, -8271.8], [2713.2, -1872.3]],
  "tallinn-harbour": [[8592.15, -4342.7], [1687.85, -1545.2]],
};

export interface MapBrief {
  sideSpawns?: Record<PerspectiveSide, [number, number]>;
  scene: string;
  sizeKm: [number, number];
  bounds: RawMapInfo["bounds"];
  layoutName: string;
  etaDisclaimer: string;
  hasCoverData: boolean;
  objectives: ObjectiveBrief[];
  anchors: ObjectiveAnchor[];
  priorsBySide: Record<PerspectiveSide, ObjectiveAnchor[]>;
  shortestLinks: ObjectiveLink[];
  miniMap: MiniMapGrid;
  elevationSummary: {
    minM: number;
    maxM: number;
    spanM: number;
    highestObjective: string | null;
    lowestObjective: string | null;
  } | null;
}

/** 典型行军速度（m/s）：轮式 90 km/h、履带 65 km/h、直升机 250 km/h、战机 950 km/h。 */
export const TRAVEL_SPEEDS_MPS = {
  wheeled: 90 / 3.6,
  tracked: 65 / 3.6,
  heli: 250 / 3.6,
  jet: 950 / 3.6,
} as const;

export const EDGE_ETA_DISCLAIMER = "地图边缘估算下界（按地图边界直线距离估算，未计入出生区偏移与绕路）";

function normalizeMapKey(name: string): string {
  // 剥离日志场景常见后缀（如 _network / _skirmish / _ranked）与标点空格
  return name
    .toLowerCase()
    .replace(/(?:[_\-\s]+(network|skirmish|ranked|matchmaking|coop|pve|mp))+$/g, "")
    .replace(/[^a-z0-9]+/g, "");
}

export function matchMapIndexEntry(index: readonly MapIndexItem[], sceneOrSlug: string | null | undefined): MapIndexItem | null {
  if (!sceneOrSlug) return null;
  const target = normalizeMapKey(sceneOrSlug);
  if (!target) return null;
  const exact = index.find(m => normalizeMapKey(m.scene) === target || normalizeMapKey(m.slug) === target);
  if (exact) return exact;
  // 仅当关键词 >= 4 字符时才做包含回退，避免 "air" 等短词误撞多张图
  if (target.length < 4) return null;
  return index.find(m => normalizeMapKey(m.scene).includes(target) || target.includes(normalizeMapKey(m.scene))) ?? null;
}

function objectiveCentroid(outline: [number, number][]): { cx: number; cz: number; radiusM: number } {
  if (!outline.length) return { cx: 0, cz: 0, radiusM: 0 };
  let sx = 0;
  let sz = 0;
  for (const [x, z] of outline) {
    sx += x;
    sz += z;
  }
  const cx = sx / outline.length;
  const cz = sz / outline.length;
  let maxR = 0;
  for (const [x, z] of outline) {
    const r = Math.hypot(x - cx, z - cz);
    if (r > maxR) maxR = r;
  }
  return { cx, cz, radiusM: Math.round(maxR) };
}

function sampleElevationBilinear(
  heights: RawMapHeights | undefined,
  rawHeights: Int16Array | null | undefined,
  x: number,
  z: number,
): number | null {
  if (!heights || !rawHeights || rawHeights.length < heights.cols * heights.rows) return null;
  const [ox, oz] = heights.origin;
  const fc = (x - ox) / heights.step;
  const fr = (z - oz) / heights.step;
  const c0 = Math.max(0, Math.min(heights.cols - 1, Math.floor(fc)));
  const r0 = Math.max(0, Math.min(heights.rows - 1, Math.floor(fr)));
  const c1 = Math.min(heights.cols - 1, c0 + 1);
  const r1 = Math.min(heights.rows - 1, r0 + 1);
  const tx = Math.max(0, Math.min(1, fc - c0));
  const tz = Math.max(0, Math.min(1, fr - r0));
  const h00 = rawHeights[r0 * heights.cols + c0] * heights.scale;
  const h10 = rawHeights[r0 * heights.cols + c1] * heights.scale;
  const h01 = rawHeights[r1 * heights.cols + c0] * heights.scale;
  const h11 = rawHeights[r1 * heights.cols + c1] * heights.scale;
  const top = h00 + (h10 - h00) * tx;
  const bot = h01 + (h11 - h01) * tx;
  const val = top + (bot - top) * tz;
  return Number.isFinite(val) ? val : null;
}

function sampleElevationM(
  heights: RawMapHeights | undefined,
  rawHeights: Int16Array | null | undefined,
  x: number,
  z: number,
): number | null {
  const val = sampleElevationBilinear(heights, rawHeights, x, z);
  return val === null ? null : Math.round(val * 10) / 10;
}

/** 沿两点直线做地形高度场通视检测（仅判断地形起伏遮蔽，不含树林/建筑）。 */
function hasTerrainLos(
  heights: RawMapHeights | undefined,
  rawHeights: Int16Array | null | undefined,
  x1: number,
  z1: number,
  offset1M: number,
  x2: number,
  z2: number,
  offset2M: number,
  steps = 14,
): boolean {
  const h1 = sampleElevationBilinear(heights, rawHeights, x1, z1);
  const h2 = sampleElevationBilinear(heights, rawHeights, x2, z2);
  if (h1 === null || h2 === null) return true;
  const y1 = h1 + offset1M;
  const y2 = h2 + offset2M;
  for (let i = 1; i < steps; i++) {
    const t = i / steps;
    const x = x1 + (x2 - x1) * t;
    const z = z1 + (z2 - z1) * t;
    const terrainY = sampleElevationBilinear(heights, rawHeights, x, z);
    if (terrainY === null) continue;
    const rayY = y1 + (y2 - y1) * t;
    if (terrainY > rayY + 0.6) return false;
  }
  return true;
}

function coverClassAt(cover: TerrainCoverGrid | null | undefined, x: number, z: number): number {
  if (!cover) return 0;
  const [a, b, c, d] = cover.sceneToPixel;
  const col = Math.floor(x * a + b);
  const row = Math.floor(z * c + d);
  if (col < 0 || row < 0 || col >= cover.width || row >= cover.height) return 0;
  return cover.pixels[row * cover.width + col] ?? 0;
}

interface CoverNeighborhood {
  centerClass: number;
  forestFrac: number;
  builtFrac: number;
  roadFrac: number;
  waterFrac: number;
  openFrac: number;
  roadQuadrants: number;
}

function sampleCoverNeighborhood(
  cover: TerrainCoverGrid | null | undefined,
  x: number,
  z: number,
  radiusM: number,
): CoverNeighborhood {
  if (!cover) {
    return {
      centerClass: 0,
      forestFrac: 0,
      builtFrac: 0,
      roadFrac: 0,
      waterFrac: 0,
      openFrac: 1,
      roadQuadrants: 0,
    };
  }
  const centerClass = coverClassAt(cover, x, z);
  let forest = 0;
  let built = 0;
  let road = 0;
  let water = 0;
  let open = 0;
  let total = 0;
  let quadMask = 0;

  // 采样中心 + 2 圈共 17 个点，速度快且稳定捕捉林缘/道路咽喉
  const rings = [0, radiusM * 0.5, radiusM];
  for (const r of rings) {
    const samples = r === 0 ? 1 : 8;
    for (let i = 0; i < samples; i++) {
      const ang = (i / samples) * Math.PI * 2;
      const dx = Math.cos(ang) * r;
      const dz = Math.sin(ang) * r;
      const cls = coverClassAt(cover, x + dx, z + dz);
      if (cls === 0) continue;
      total++;
      if (cls === TERRAIN_CLASS.forest) forest++;
      else if (cls === TERRAIN_CLASS.built) built++;
      else if (cls === TERRAIN_CLASS.road || cls === TERRAIN_CLASS.runway) {
        road++;
        if (r > 0) {
          const q = (dx >= 0 ? 1 : 0) | (dz >= 0 ? 2 : 0);
          quadMask |= 1 << q;
        }
      } else if (cls === TERRAIN_CLASS.water) water++;
      else open++;
    }
  }
  if (total === 0) {
    return { centerClass, forestFrac: 0, builtFrac: 0, roadFrac: 0, waterFrac: 0, openFrac: 1, roadQuadrants: 0 };
  }
  let roadQuadrants = 0;
  for (let b = 0; b < 4; b++) {
    if ((quadMask & (1 << b)) !== 0) roadQuadrants++;
  }
  return {
    centerClass,
    forestFrac: forest / total,
    builtFrac: built / total,
    roadFrac: road / total,
    waterFrac: water / total,
    openFrac: open / total,
    roadQuadrants,
  };
}

function clamp01(v: number): number {
  return Math.max(0, Math.min(1, v));
}

function normPoint(bounds: RawMapInfo["bounds"], x: number, z: number): [number, number] {
  const dx = Math.max(1, bounds.xmax - bounds.xmin);
  const dz = Math.max(1, bounds.zmax - bounds.zmin);
  return [
    Math.round(clamp01((x - bounds.xmin) / dx) * 1000) / 1000,
    Math.round(clamp01((z - bounds.zmin) / dz) * 1000) / 1000,
  ];
}

// scripts/bake-gnn-anchors.py stores one tuple per pick to keep the complete table compact.
type BakedAnchor = [x: number, z: number, score: number, objective: string, tags: string[]];
const priorsByMap: Readonly<Record<string, typeof bakedAnchors.airbase>> = bakedAnchors;
const tagLabels: Record<string, string> = {
  road: "贴路", forest: "近林", elev: "高于点位", low: "低于点位", level: "与点位齐平",
};

function buildPriorAnchors(slug: string, bounds: RawMapInfo["bounds"], objectives: ObjectiveBrief[]) {
  const result: Record<PerspectiveSide, ObjectiveAnchor[]> = { alpha: [], bravo: [] };
  if (!Object.hasOwn(priorsByMap, slug)) return result;
  const byName = new Map(objectives.map(o => [o.name, o]));
  for (const side of ["alpha", "bravo"] as const) {
    for (const role of ["recon", "airDefense"] as const) {
      const entries = priorsByMap[slug][side][role];
      for (const [rank, row] of entries.entries()) {
        const [x, z, score, name, tags] = row as BakedAnchor;
        const obj = byName.get(name);
        if (!obj) continue;
        const [nx, nz] = normPoint(bounds, x, z);
        const recon = role === "recon";
        const label = recon ? "侦察眼位" : "防空位";
        const coverTag = tags.map(t => tagLabels[t]).join(" · ");
        result[side].push({
          id: `prior-${slug}-${side}-${role}-${rank + 1}`, kind: recon ? "recon" : "sam_supply",
          badge: recon ? "侦" : "防", label, objectiveUid: obj.uid, objectiveName: name,
          x, z, nx, nz, distFromObjWu: Math.round(Math.hypot(x - obj.cx, z - obj.cz)),
          elevationM: null, deltaElevM: null, coverTag, priorScore: score,
          rationale: `Residual-GATv2 · ${side === "alpha" ? "Alpha" : "Bravo"} ${label} #${rank + 1}/5 · 模型分 ${score.toFixed(3)} · ${coverTag}`,
        });
      }
    }
  }
  return result;
}

function inSafeBounds(bounds: RawMapInfo["bounds"], x: number, z: number, insetM = 140): boolean {
  return (
    x >= bounds.xmin + insetM
    && x <= bounds.xmax - insetM
    && z >= bounds.zmin + insetM
    && z <= bounds.zmax - insetM
  );
}

function buildMiniMapGrid(
  bounds: RawMapInfo["bounds"],
  heights: RawMapHeights | undefined,
  rawHeights: Int16Array | null | undefined,
  cover: TerrainCoverGrid | null | undefined,
  elevRange: { minM: number; maxM: number } | null,
  cols = 88,
  rows = 88,
): MiniMapGrid {
  const elevNorm = new Array<number>(cols * rows);
  const coverCells = new Array<number>(cols * rows);
  const dx = Math.max(1, bounds.xmax - bounds.xmin);
  const dz = Math.max(1, bounds.zmax - bounds.zmin);
  const minM = elevRange?.minM ?? 0;
  const spanM = Math.max(0.5, (elevRange?.maxM ?? 1) - minM);

  for (let r = 0; r < rows; r++) {
    const z = bounds.zmin + ((r + 0.5) / rows) * dz;
    for (let c = 0; c < cols; c++) {
      const x = bounds.xmin + ((c + 0.5) / cols) * dx;
      const idx = r * cols + c;
      const h = sampleElevationBilinear(heights, rawHeights, x, z);
      elevNorm[idx] = h === null ? 0.5 : Math.round(clamp01((h - minM) / spanM) * 100) / 100;

      if (!cover) {
        coverCells[idx] = TERRAIN_CLASS.open;
      } else {
        // 单元格内做 2x2 子采样，按战术优先级保留水体/道路/建筑/树林
        const subDx = (dx / cols) * 0.25;
        const subDz = (dz / rows) * 0.25;
        let hasWater = false;
        let hasRoad = false;
        let hasBuilt = false;
        let hasForest = false;
        for (const sx of [-subDx, subDx]) {
          for (const sz of [-subDz, subDz]) {
            const cls = coverClassAt(cover, x + sx, z + sz);
            if (cls === TERRAIN_CLASS.water) hasWater = true;
            else if (cls === TERRAIN_CLASS.road || cls === TERRAIN_CLASS.runway) hasRoad = true;
            else if (cls === TERRAIN_CLASS.built) hasBuilt = true;
            else if (cls === TERRAIN_CLASS.forest) hasForest = true;
          }
        }
        coverCells[idx] = hasWater
          ? TERRAIN_CLASS.water
          : hasRoad
            ? TERRAIN_CLASS.road
            : hasBuilt
              ? TERRAIN_CLASS.built
              : hasForest
                ? TERRAIN_CLASS.forest
                : TERRAIN_CLASS.open;
      }
    }
  }
  return { cols, rows, elevNorm, cover: coverCells };
}

interface ObjectiveBase {
  uid: number;
  name: string;
  cx: number;
  cz: number;
  centroid: { x: number; z: number };
  radiusM: number;
  elevationM: number | null;
  outline: [number, number][];
}

/** 为单个排位点位计算三类真实地形战术锚点：① 侦察眼位、② 反斜面防空/补给位、③ 路网咽喉伏击位。 */
function computeObjectiveAnchors(
  obj: ObjectiveBase,
  neighbor: ObjectiveBase | null,
  objectives: readonly ObjectiveBase[],
  mapCenter: { x: number; z: number },
  elevSpanM: number,
  bounds: RawMapInfo["bounds"],
  heights: RawMapHeights | undefined,
  rawHeights: Int16Array | null | undefined,
  cover: TerrainCoverGrid | null | undefined,
): ObjectiveAnchor[] {
  const anchors: ObjectiveAnchor[] = [];
  const objElev = obj.elevationM ?? 0;
  const objSamplePts: [number, number][] = [
    [obj.cx, obj.cz],
    [obj.cx + obj.radiusM * 0.55, obj.cz],
    [obj.cx - obj.radiusM * 0.55, obj.cz],
    [obj.cx, obj.cz + obj.radiusM * 0.55],
    [obj.cx, obj.cz - obj.radiusM * 0.55],
  ];

  const makeAnchor = (
    kind: AnchorKind,
    badge: "①" | "②" | "③",
    label: string,
    x: number,
    z: number,
    coverTag: string,
    rationale: string,
  ): ObjectiveAnchor => {
    const [nx, nz] = normPoint(bounds, x, z);
    const elev = sampleElevationM(heights, rawHeights, x, z);
    const deltaElevM = elev !== null && obj.elevationM !== null
      ? Math.round((elev - obj.elevationM) * 10) / 10
      : null;
    return {
      id: `${obj.uid}-${kind}`,
      kind,
      badge,
      label,
      objectiveUid: obj.uid,
      objectiveName: obj.name,
      x: Math.round(x),
      z: Math.round(z),
      nx,
      nz,
      distFromObjWu: Math.round(Math.hypot(x - obj.centroid.x, z - obj.centroid.z)),
      elevationM: elev,
      deltaElevM,
      coverTag,
      rationale,
    };
  };

  // ① 侦察眼位：优先林缘(2×隐蔽)/楼缘 + 高点 + 对目标区高通视率
  {
    // 2,533 个排位侦察落点到目标区中心的中位数为 345.8 wu。
    const radii = [180, 260, 346, 420];
    let best: { x: number; z: number; score: number; losPct: number; coverTag: string; deltaH: number } | null = null;
    for (const r of radii) {
      const steps = 24;
      for (let i = 0; i < steps; i++) {
        const ang = (i / steps) * Math.PI * 2;
        const x = Math.round(obj.cx + Math.cos(ang) * r);
        const z = Math.round(obj.cz + Math.sin(ang) * r);
        const distance = Math.hypot(x - obj.centroid.x, z - obj.centroid.z);
        if (distance < 180 || distance > 420) continue;
        if (!inSafeBounds(bounds, x, z)) continue;
        // 回放按最近目标区归属。相邻点密集时，避免把隔壁圈内的位置算作本点侦察位。
        if (objectives.some(o => o !== obj && Math.hypot(x - o.centroid.x, z - o.centroid.z) < distance)) continue;
        const cov = sampleCoverNeighborhood(cover, x, z, 55);
        if (cov.centerClass === TERRAIN_CLASS.water || cov.waterFrac > 0.15) continue;

        let visiblePts = 0;
        for (const [tx, tz] of objSamplePts) {
          if (hasTerrainLos(heights, rawHeights, x, z, 2.5, tx, tz, 2.0, 12)) {
            visiblePts++;
          }
        }
        const losFrac = visiblePts / objSamplePts.length;
        const elev = sampleElevationBilinear(heights, rawHeights, x, z);
        const deltaH = elev !== null && obj.elevationM !== null ? elev - obj.elevationM : 0;

        let score = losFrac * 46 + Math.max(-12, Math.min(28, deltaH * 1.45));
        let coverTag = "开阔高坡";
        if (cover) {
          if (cov.forestFrac >= 0.22 && cov.forestFrac <= 0.8) {
            score += 24;
            coverTag = "林缘 2×隐蔽";
          } else if (cov.forestFrac > 0.8) {
            score += 10;
            coverTag = "密林掩护";
          } else if (cov.builtFrac >= 0.18 && cov.builtFrac <= 0.78) {
            score += 18;
            coverTag = "楼缘掩护";
          } else if (cov.openFrac > 0.85) {
            score -= 8;
          }
        }
        // 近路加分保留视线与隐蔽的作用。roadFrac 同时覆盖道路和跑道。
        if (cov.roadFrac >= 0.05) {
          score += 12;
          coverTag = `贴路 · ${coverTag}`;
        }
        score -= Math.abs(distance - 346) * 0.035;
        if (!best || score > best.score) {
          best = { x, z, score, losPct: Math.round(losFrac * 100), coverTag, deltaH };
        }
      }
    }
    if (best) {
      const hText = best.deltaH >= 1.5
        ? `高于点位 +${best.deltaH.toFixed(1)}m`
        : best.deltaH <= -1.5
          ? `低于点位 ${best.deltaH.toFixed(1)}m`
          : "与点位平齐";
      anchors.push(
        makeAnchor(
          "recon",
          "①",
          "侦察眼位",
          best.x,
          best.z,
          best.coverTag,
          `${best.coverTag}，${hText}，对 ${obj.name} 点内地形通视率 ${best.losPct}%，适合先手架设狙击/侦察车点亮敌方前推`,
        ),
      );
    }
  }

  // ② 机动防空/补给位（按实测 1.3.0.1 排位落位修正：82% 贴路 + 43% 靠林缘 + 距战线后方 450–800 wu 全局伞；
  // 地形反斜面仅作为起伏图加分项，避免平图把防空赶进远离路网的孤立沟壑）。
  {
    const outDx = obj.cx - mapCenter.x;
    const outDz = obj.cz - mapCenter.z;
    const outLen = Math.hypot(outDx, outDz);
    const outUx = outLen > 50 ? outDx / outLen : 0;
    const outUz = outLen > 50 ? outDz / outLen : 1;

    const threatX = outLen > 50 ? (obj.cx + mapCenter.x) * 0.5 : mapCenter.x + 600;
    const threatZ = outLen > 50 ? (obj.cz + mapCenter.z) * 0.5 : mapCenter.z;
    const hillyMap = elevSpanM >= 18;

    // 450–800 wu（地图坐标即 wu，1 wu = 2 UI m）是排位重防空与补给的黄金机动纵深
    const radii = [480, 640, 800];
    let best: {
      x: number;
      z: number;
      score: number;
      reverseSlope: boolean;
      nearRoad: boolean;
      forestEdge: boolean;
      coverTag: string;
      distM: number;
    } | null = null;
    for (const r of radii) {
      const steps = 24;
      for (let i = 0; i < steps; i++) {
        const ang = (i / steps) * Math.PI * 2;
        const vx = Math.cos(ang);
        const vz = Math.sin(ang);
        const x = obj.cx + vx * r;
        const z = obj.cz + vz * r;
        if (!inSafeBounds(bounds, x, z)) continue;
        const cov = sampleCoverNeighborhood(cover, x, z, 85);
        if (cov.centerClass === TERRAIN_CLASS.water || cov.waterFrac > 0.15) continue;
        // 实测高分段重防空 0% 进楼，避开纯建筑核心区
        if (cov.centerClass === TERRAIN_CLASS.built || cov.builtFrac > 0.45) continue;

        const highAltClear = hasTerrainLos(heights, rawHeights, x, z, 4.0, obj.cx, obj.cz, 420, 10);
        const groundBlockedObj = !hasTerrainLos(heights, rawHeights, x, z, 2.5, obj.cx, obj.cz, 2.5, 14);
        const groundBlockedMid = !hasTerrainLos(heights, rawHeights, x, z, 2.5, threatX, threatZ, 2.5, 14);
        const elev = sampleElevationBilinear(heights, rawHeights, x, z);
        const midElev = sampleElevationBilinear(heights, rawHeights, (x + obj.cx) * 0.5, (z + obj.cz) * 0.5);
        const ridgeDelta = midElev !== null && elev !== null ? midElev - elev : 0;
        const reverseSlope = hillyMap && (groundBlockedObj || groundBlockedMid) && highAltClear && ridgeDelta >= 3.5;

        const outerAlign = vx * outUx + vz * outUz; // 偏好点位后方/外侧纵深
        const nearRoad = cov.roadFrac >= 0.05 || cov.centerClass === TERRAIN_CLASS.road;
        const forestEdge = cov.forestFrac >= 0.14 && cov.forestFrac <= 0.68;

        // 核心权重：贴路机动(防反炮快撤) + 林缘隐蔽 + 450-800 wu 后方纵深 + 跨点防空伞覆盖
        let score = outerAlign * 20;
        if (neighbor) {
          // 兼顾相邻点位的全局防空伞加分（离邻点越近覆盖越多战线）
          const dNeighbor = Math.hypot(x - neighbor.cx, z - neighbor.cz);
          const objToNeighbor = Math.max(1, Math.hypot(obj.cx - neighbor.cx, obj.cz - neighbor.cz));
          if (dNeighbor <= objToNeighbor + 350) score += 12;
        }
        if (cover) {
          if (nearRoad) score += 34 + Math.min(10, cov.roadQuadrants * 3);
          else score -= 12; // 远离路网的偏僻区域在平图/换位场景明显扣分
          if (forestEdge) score += 24;
          else if (cov.forestFrac > 0.75) score -= 8;
        }
        // 起伏图反斜面加分（严格限幅，不压过路网可达与林缘隐蔽）
        if (reverseSlope) score += 18;
        else if (hillyMap && ridgeDelta >= 3.0) score += Math.min(10, ridgeDelta * 1.8);
        if (!highAltClear) score -= 32;
        // 避免和 ① 侦察眼位重叠过近
        const recon = anchors[0];
        if (recon && Math.hypot(x - recon.x, z - recon.z) < 260) score -= 24;

        let coverTag = "机动纵深位";
        if (nearRoad && forestEdge) coverTag = reverseSlope ? "贴路林缘+反斜面" : "贴路林缘防空伞";
        else if (nearRoad) coverTag = reverseSlope ? "贴路反斜面" : "贴路快撤防空位";
        else if (forestEdge) coverTag = reverseSlope ? "林缘反斜面" : "林缘隐蔽补给位";
        else if (reverseSlope) coverTag = "起伏反斜面";

        if (!best || score > best.score) {
          best = { x, z, score, reverseSlope, nearRoad, forestEdge, coverTag, distM: Math.round(r) };
        }
      }
    }
    if (best) {
      const features: string[] = [];
      if (best.nearRoad) features.push("贴路可达、开火后 15–25s 易快撤防反炮");
      if (best.forestEdge) features.push("靠林缘隐蔽");
      if (best.reverseSlope) features.push("兼有起伏反斜面遮蔽地面直瞄");
      const featText = features.length ? features.join("，") : "位于战线后方纵深，高空射界通畅";
      const desc = `${best.coverTag}（距点 ${best.distM} wu），${featText}，适合重防空短开雷达撑起跨点空域伞与补给中转`;
      anchors.push(makeAnchor("sam_supply", "②", "防空/补给机动位", best.x, best.z, best.coverTag, desc));
    }
  }

  // ③ 路网咽喉伏击位：道路交汇/主干道 + 紧邻林地或楼区掩体
  {
    const radii = [
      Math.max(obj.radiusM + 70, 200),
      Math.max(obj.radiusM + 250, 420),
      Math.max(obj.radiusM + 480, 680),
    ];
    let best: { x: number; z: number; score: number; hasRoad: boolean; coverTag: string; junctions: number } | null = null;
    for (const r of radii) {
      const steps = 32;
      for (let i = 0; i < steps; i++) {
        const ang = (i / steps) * Math.PI * 2;
        const x = obj.cx + Math.cos(ang) * r;
        const z = obj.cz + Math.sin(ang) * r;
        if (!inSafeBounds(bounds, x, z)) continue;
        const cov = sampleCoverNeighborhood(cover, x, z, 75);
        if (cov.centerClass === TERRAIN_CLASS.water || cov.waterFrac > 0.15) continue;

        let score = 0;
        let hasRoad = false;
        let coverTag = "通道卡点";

        if (cover) {
          const nearRoad = cov.roadFrac >= 0.05 || cov.centerClass === TERRAIN_CLASS.road;
          if (!nearRoad) continue;
          hasRoad = true;
          score += 32 + Math.min(20, cov.roadFrac * 80) + cov.roadQuadrants * 8;
          if (cov.forestFrac >= 0.16 && cov.builtFrac >= 0.12) {
            score += 24;
            coverTag = "路网+林楼伏击";
          } else if (cov.forestFrac >= 0.16) {
            score += 20;
            coverTag = "路侧林带伏击";
          } else if (cov.builtFrac >= 0.14) {
            score += 18;
            coverTag = "街口楼区伏击";
          } else {
            coverTag = "主干道咽喉";
          }
        } else if (neighbor) {
          // 无地表分类图时的降级方案：朝向最近邻点连线中段卡点
          const nxDir = neighbor.cx - obj.cx;
          const nzDir = neighbor.cz - obj.cz;
          const nLen = Math.max(1, Math.hypot(nxDir, nzDir));
          const align = (Math.cos(ang) * nxDir + Math.sin(ang) * nzDir) / nLen;
          score += align * 35;
          coverTag = `通往 ${neighbor.name} 走廊`;
        }

        const elev = sampleElevationBilinear(heights, rawHeights, x, z);
        if (elev !== null) {
          score += Math.max(-6, Math.min(10, (elev - objElev) * 0.5));
        }
        // 与前两个锚点保持一定空间区分度
        for (const prev of anchors) {
          if (Math.hypot(x - prev.x, z - prev.z) < 220) score -= 18;
        }
        if (!best || score > best.score) {
          best = { x, z, score, hasRoad, coverTag, junctions: cov.roadQuadrants };
        }
      }
    }

    // 若半径内无道路（极端岛屿/荒漠点），退回邻点走廊方向
    if (!best && neighbor) {
      const dx = neighbor.cx - obj.cx;
      const dz = neighbor.cz - obj.cz;
      const len = Math.max(1, Math.hypot(dx, dz));
      const d = Math.min(len * 0.45, Math.max(obj.radiusM + 180, 360));
      const x = obj.cx + (dx / len) * d;
      const z = obj.cz + (dz / len) * d;
      if (inSafeBounds(bounds, x, z, 60)) {
        best = { x, z, score: 10, hasRoad: false, coverTag: `通往 ${neighbor.name} 通道`, junctions: 0 };
      }
    }

    if (best) {
      const desc = best.hasRoad
        ? `${best.coverTag}${best.junctions >= 3 ? "（多向路口）" : ""}，可利用侧翼掩体伏击增援 ${obj.name} 的轮式纵队与补给车`
        : `${best.coverTag}，卡住点位间主转点轴线，拦截敌方增援与反扑装甲`;
      anchors.push(makeAnchor("ambush", "③", "路网咽喉伏击", best.x, best.z, best.coverTag, desc));
    }
  }

  return anchors;
}

function etaSeconds(distM: number, speedMps: number): number {
  return Math.max(1, Math.round(distM / speedMps));
}

export function formatEta(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${m}:${String(rem).padStart(2, "0")}`;
}

/** 由 map.json 与可选 terrain-heights.bin / terrain-classes.png 纯函数构建地图战术速查卡与三类锚点。 */
export function buildMapBrief(
  info: RawMapInfo,
  rawHeights?: Int16Array | null,
  coverGrid?: TerrainCoverGrid | null,
  slug = info.scene.toLowerCase().replace(/\s+/g, "-"),
  layout: MapBriefLayout = "matchmaking",
): MapBrief {
  const selectedLayout = layout !== "matchmaking" || info.layouts?.matchmaking?.length ? layout
    : info.layouts?.["5v5"]?.length ? "5v5" : null;
  // For a known live layout, an absent or incomplete UID list cannot give tactical points.
  const layoutIds = selectedLayout ? info.layouts?.[selectedLayout] ?? [] : null;
  const byUid = new Map(info.objectives.map(o => [o.uid, o]));
  const unavailable = layout !== "matchmaking" && (!layoutIds?.length || layoutIds.some(uid => !byUid.has(uid)));
  const layoutName = unavailable ? `${layout}（无点位数据）`
    : selectedLayout === "matchmaking" ? "matchmaking（排位布局）"
      : selectedLayout ?? "全部目标区";

  const selected = unavailable ? [] : layoutIds
    ? layoutIds.map(uid => byUid.get(uid)).filter((o): o is RawMapObjective => !!o)
    : info.objectives;

  const baseObjs = selected.map((o) => {
    const { cx, cz, radiusM } = objectiveCentroid(o.outline);
    const elevationM = sampleElevationM(info.heights, rawHeights, cx, cz);
    const edgeDistM = Math.max(
      0,
      Math.round(
        Math.min(
          Math.abs(cx - info.bounds.xmin),
          Math.abs(info.bounds.xmax - cx),
          Math.abs(cz - info.bounds.zmin),
          Math.abs(info.bounds.zmax - cz),
        ),
      ),
    );
    const [nx, nz] = normPoint(info.bounds, cx, cz);
    const outlineNorm = o.outline.map(([px, pz]) => normPoint(info.bounds, px, pz));
    return {
      uid: o.uid,
      name: o.name,
      cx: Math.round(cx),
      cz: Math.round(cz),
      centroid: { x: cx, z: cz },
      nx,
      nz,
      outline: o.outline,
      outlineNorm,
      radiusM,
      elevationM,
      edgeLowerBound: {
        edgeDistM,
        wheeledSec: etaSeconds(edgeDistM, TRAVEL_SPEEDS_MPS.wheeled),
        trackedSec: etaSeconds(edgeDistM, TRAVEL_SPEEDS_MPS.tracked),
        heliSec: etaSeconds(edgeDistM, TRAVEL_SPEEDS_MPS.heli),
        jetSec: etaSeconds(edgeDistM, TRAVEL_SPEEDS_MPS.jet),
      },
    };
  });

  // 高程统计与中位数对比
  const validElevs = baseObjs
    .map(o => o.elevationM)
    .filter((v): v is number => v !== null)
    .sort((a, b) => a - b);
  const medianElev = validElevs.length
    ? validElevs[Math.floor(validElevs.length / 2)]
    : null;
  const elevSpan = validElevs.length ? validElevs[validElevs.length - 1] - validElevs[0] : 0;

  let highestObj: { name: string; elev: number } | null = null;
  let lowestObj: { name: string; elev: number } | null = null;
  for (const o of baseObjs) {
    if (o.elevationM === null) continue;
    if (!highestObj || o.elevationM > highestObj.elev) highestObj = { name: o.name, elev: o.elevationM };
    if (!lowestObj || o.elevationM < lowestObj.elev) lowestObj = { name: o.name, elev: o.elevationM };
  }

  // 全图高度极值
  let elevationSummary: MapBrief["elevationSummary"] = null;
  let elevRange: { minM: number; maxM: number } | null = null;
  if (info.heights && rawHeights && rawHeights.length > 0) {
    let minRaw = Infinity;
    let maxRaw = -Infinity;
    for (let i = 0; i < rawHeights.length; i++) {
      const v = rawHeights[i];
      if (v < minRaw) minRaw = v;
      if (v > maxRaw) maxRaw = v;
    }
    const minM = Math.round(minRaw * info.heights.scale * 10) / 10;
    const maxM = Math.round(maxRaw * info.heights.scale * 10) / 10;
    elevRange = { minM, maxM };
    elevationSummary = {
      minM,
      maxM,
      spanM: Math.round((maxM - minM) * 10) / 10,
      highestObjective: highestObj ? `${highestObj.name} (${highestObj.elev}m)` : null,
      lowestObjective: lowestObj ? `${lowestObj.name} (${lowestObj.elev}m)` : null,
    };
  }

  // 点位间距离与最近邻
  const links: ObjectiveLink[] = [];
  const nearest = new Map<number, { name: string; distM: number; wheeledSec: number; trackedSec: number }>();
  const nearestBase = new Map<number, { obj: ObjectiveBase; distM: number }>();
  for (let i = 0; i < baseObjs.length; i++) {
    const a = baseObjs[i];
    for (let j = i + 1; j < baseObjs.length; j++) {
      const b = baseObjs[j];
      const distM = Math.round(Math.hypot(a.cx - b.cx, a.cz - b.cz));
      const wheeledSec = etaSeconds(distM, TRAVEL_SPEEDS_MPS.wheeled);
      const trackedSec = etaSeconds(distM, TRAVEL_SPEEDS_MPS.tracked);
      links.push({ from: a.name, to: b.name, distM, wheeledSec, trackedSec });
      const prevA = nearest.get(a.uid);
      if (!prevA || distM < prevA.distM) {
        nearest.set(a.uid, { name: b.name, distM, wheeledSec, trackedSec });
        nearestBase.set(a.uid, { obj: b, distM });
      }
      const prevB = nearest.get(b.uid);
      if (!prevB || distM < prevB.distM) {
        nearest.set(b.uid, { name: a.name, distM, wheeledSec, trackedSec });
        nearestBase.set(b.uid, { obj: a, distM });
      }
    }
  }
  links.sort((a, b) => a.distM - b.distM);

  const mapCenter = baseObjs.length
    ? {
        x: baseObjs.reduce((s, o) => s + o.cx, 0) / baseObjs.length,
        z: baseObjs.reduce((s, o) => s + o.cz, 0) / baseObjs.length,
      }
    : {
        x: (info.bounds.xmin + info.bounds.xmax) * 0.5,
        z: (info.bounds.zmin + info.bounds.zmax) * 0.5,
      };

  const allAnchors: ObjectiveAnchor[] = [];
  const objectives: ObjectiveBrief[] = baseObjs.map((o) => {
    let relativeElevationM: number | null = null;
    let terrainTag: ObjectiveBrief["terrainTag"] = "无高程";
    if (o.elevationM !== null && medianElev !== null) {
      relativeElevationM = Math.round((o.elevationM - medianElev) * 10) / 10;
      const threshold = Math.max(4, elevSpan * 0.25);
      if (highestObj && o.name === highestObj.name && elevSpan >= 6) {
        terrainTag = "高地制高点";
      } else if (relativeElevationM >= threshold) {
        terrainTag = "高坡";
      } else if (relativeElevationM <= -threshold) {
        terrainTag = "低洼谷地";
      } else {
        terrainTag = "平地";
      }
    }
    const anchors = computeObjectiveAnchors(
      o,
      nearestBase.get(o.uid)?.obj ?? null,
      baseObjs,
      mapCenter,
      elevationSummary?.spanM ?? 0,
      info.bounds,
      info.heights,
      rawHeights,
      coverGrid,
    );
    allAnchors.push(...anchors);
    return {
      uid: o.uid,
      name: o.name,
      cx: o.cx,
      cz: o.cz,
      nx: o.nx,
      nz: o.nz,
      outlineNorm: o.outlineNorm,
      radiusM: o.radiusM,
      elevationM: o.elevationM,
      relativeElevationM,
      terrainTag,
      edgeLowerBound: o.edgeLowerBound,
      nearestNeighbor: nearest.get(o.uid) ?? null,
      anchors,
    };
  });

  // 按高程降序（无高程按名称）方便迅速看出制高点
  objectives.sort((a, b) => {
    if (a.elevationM !== null && b.elevationM !== null && a.elevationM !== b.elevationM) {
      return b.elevationM - a.elevationM;
    }
    return a.name.localeCompare(b.name);
  });

  const sideSpawns = Object.hasOwn(SIDE_SPAWNS, slug) ? SIDE_SPAWNS[slug] : undefined;
  const miniMap = buildMiniMapGrid(info.bounds, info.heights, rawHeights, coverGrid, elevRange);

  return {
    scene: info.scene,
    sideSpawns: sideSpawns && { alpha: sideSpawns[0], bravo: sideSpawns[1] },
    sizeKm: [Math.round(info.size[0] / 100) / 10, Math.round(info.size[1] / 100) / 10],
    bounds: info.bounds,
    layoutName,
    etaDisclaimer: EDGE_ETA_DISCLAIMER,
    hasCoverData: !!coverGrid,
    objectives,
    anchors: allAnchors,
    priorsBySide: buildPriorAnchors(slug, info.bounds, objectives),
    shortestLinks: links.slice(0, 6),
    miniMap,
    elevationSummary,
  };
}

let cachedIndex: Promise<MapIndexItem[]> | null = null;
const cachedBriefs = new Map<string, Promise<MapBrief>>();

export function fetchMapIndex(base = "/replay-maps"): Promise<MapIndexItem[]> {
  if (!cachedIndex) {
    cachedIndex = fetch(`${base.replace(/\/$/, "")}/index.json`).then((r) => {
      if (!r.ok) throw new Error(`地图索引读取失败 (${r.status})`);
      return r.json() as Promise<MapIndexItem[]>;
    }).catch((err) => {
      cachedIndex = null;
      throw err;
    });
  }
  return cachedIndex;
}

async function fetchCoverGrid(key: string): Promise<TerrainCoverGrid | null> {
  if (typeof createImageBitmap !== "function") return null;
  try {
    const [metaRes, imgRes] = await Promise.all([
      fetch(`${key}/terrain-classes.json`),
      fetch(`${key}/terrain-classes.png`),
    ]);
    if (!metaRes.ok || !imgRes.ok) return null;
    const meta = (await metaRes.json()) as { size: [number, number]; sceneToPixel: [number, number, number, number] };
    const bitmap = await createImageBitmap(await imgRes.blob());
    const [width, height] = meta.size;
    let data: Uint8ClampedArray;
    if (typeof OffscreenCanvas !== "undefined") {
      const canvas = new OffscreenCanvas(width, height);
      const ctx = canvas.getContext("2d")!;
      ctx.drawImage(bitmap, 0, 0);
      data = ctx.getImageData(0, 0, width, height).data;
    } else {
      const canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      const ctx = canvas.getContext("2d")!;
      ctx.drawImage(bitmap, 0, 0);
      data = ctx.getImageData(0, 0, width, height).data;
    }
    bitmap.close();
    const pixels = new Uint8Array(width * height);
    for (let i = 0; i < pixels.length; i++) pixels[i] = data[i * 4];
    return { pixels, width, height, sceneToPixel: meta.sceneToPixel };
  } catch {
    return null;
  }
}

export function loadMapBrief(slug: string, base = "/replay-maps", layout: MapBriefLayout = "matchmaking"): Promise<MapBrief> {
  const root = base.replace(/\/$/, "");
  const path = `${root}/${slug}`;
  const key = JSON.stringify([path, layout]);
  let pending = cachedBriefs.get(key);
  if (!pending) {
    pending = (async () => {
      const infoRes = await fetch(`${path}/map.json`);
      if (!infoRes.ok) throw new Error(`地图 ${slug} 数据读取失败 (${infoRes.status})`);
      const info = (await infoRes.json()) as RawMapInfo;
      const [rawHeights, coverGrid] = await Promise.all([
        (async () => {
          if (!info.heights) return null;
          try {
            const binRes = await fetch(`${path}/terrain-heights.bin`);
            if (!binRes.ok) return null;
            return new Int16Array(await binRes.arrayBuffer());
          } catch {
            return null;
          }
        })(),
        fetchCoverGrid(path),
      ]);
      return buildMapBrief(info, rawHeights, coverGrid, slug, layout);
    })().catch((err) => {
      cachedBriefs.delete(key);
      throw err;
    });
    cachedBriefs.set(key, pending);
  }
  return pending;
}
