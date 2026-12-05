// 地图战术速查卡片纯计算层：读取内置 22 张地图的 map.json 与 terrain-heights.bin，
// 输出排位点位布局、点位间机动距离/耗时、高程起伏排序，以及显式标注「地图边缘估算下界」的各兵种到点下界 ETA。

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

export interface EdgeEtaLowerBound {
  /** 与最近地图边界的直线距离（米），不含实际出生线内缩与绕路系数。 */
  edgeDistM: number;
  wheeledSec: number;
  trackedSec: number;
  heliSec: number;
  jetSec: number;
}

export interface ObjectiveBrief {
  uid: number;
  name: string;
  cx: number;
  cz: number;
  radiusM: number;
  elevationM: number | null;
  relativeElevationM: number | null;
  terrainTag: "高地制高点" | "高坡" | "平地" | "低洼谷地" | "无高程";
  /** 显式下界：按地图边界直线距离与典型速度估算的到达时间下界。 */
  edgeLowerBound: EdgeEtaLowerBound;
  nearestNeighbor: { name: string; distM: number; wheeledSec: number; trackedSec: number } | null;
}

export interface ObjectiveLink {
  from: string;
  to: string;
  distM: number;
  wheeledSec: number;
  trackedSec: number;
}

export interface MapBrief {
  scene: string;
  sizeKm: [number, number];
  layoutName: string;
  etaDisclaimer: string;
  objectives: ObjectiveBrief[];
  shortestLinks: ObjectiveLink[];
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

function sampleElevationM(
  heights: RawMapHeights | undefined,
  rawHeights: Int16Array | null | undefined,
  x: number,
  z: number,
): number | null {
  if (!heights || !rawHeights || rawHeights.length < heights.cols * heights.rows) return null;
  const [ox, oz] = heights.origin;
  const col = Math.max(0, Math.min(heights.cols - 1, Math.round((x - ox) / heights.step)));
  const row = Math.max(0, Math.min(heights.rows - 1, Math.round((z - oz) / heights.step)));
  const val = rawHeights[row * heights.cols + col];
  return Number.isFinite(val) ? Math.round(val * heights.scale * 10) / 10 : null;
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

/** 由 map.json 与可选 terrain-heights.bin 纯函数构建地图战术速查卡。 */
export function buildMapBrief(info: RawMapInfo, rawHeights?: Int16Array | null): MapBrief {
  const layoutIds = info.layouts?.matchmaking?.length
    ? info.layouts.matchmaking
    : info.layouts?.["5v5"]?.length
      ? info.layouts["5v5"]
      : null;
  const layoutName = info.layouts?.matchmaking?.length
    ? "matchmaking（排位布局）"
    : info.layouts?.["5v5"]?.length
      ? "5v5"
      : "全部目标区";

  const byUid = new Map(info.objectives.map(o => [o.uid, o]));
  const selected = layoutIds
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
    return {
      uid: o.uid,
      name: o.name,
      cx: Math.round(cx),
      cz: Math.round(cz),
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
      }
      const prevB = nearest.get(b.uid);
      if (!prevB || distM < prevB.distM) {
        nearest.set(b.uid, { name: a.name, distM, wheeledSec, trackedSec });
      }
    }
  }
  links.sort((a, b) => a.distM - b.distM);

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
    return {
      ...o,
      relativeElevationM,
      terrainTag,
      nearestNeighbor: nearest.get(o.uid) ?? null,
    };
  });

  // 按高程降序（无高程按名称）方便迅速看出制高点
  objectives.sort((a, b) => {
    if (a.elevationM !== null && b.elevationM !== null && a.elevationM !== b.elevationM) {
      return b.elevationM - a.elevationM;
    }
    return a.name.localeCompare(b.name);
  });

  return {
    scene: info.scene,
    sizeKm: [Math.round(info.size[0] / 100) / 10, Math.round(info.size[1] / 100) / 10],
    layoutName,
    etaDisclaimer: EDGE_ETA_DISCLAIMER,
    objectives,
    shortestLinks: links.slice(0, 6),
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

export function loadMapBrief(slug: string, base = "/replay-maps"): Promise<MapBrief> {
  const root = base.replace(/\/$/, "");
  const key = `${root}/${slug}`;
  let pending = cachedBriefs.get(key);
  if (!pending) {
    pending = (async () => {
      const infoRes = await fetch(`${key}/map.json`);
      if (!infoRes.ok) throw new Error(`地图 ${slug} 数据读取失败 (${infoRes.status})`);
      const info = (await infoRes.json()) as RawMapInfo;
      let rawHeights: Int16Array | null = null;
      if (info.heights) {
        try {
          const binRes = await fetch(`${key}/terrain-heights.bin`);
          if (binRes.ok) {
            const buf = await binRes.arrayBuffer();
            rawHeights = new Int16Array(buf);
          }
        } catch {
          // 缺失高度场时照常展示点位与直线 ETA
        }
      }
      return buildMapBrief(info, rawHeights);
    })().catch((err) => {
      cachedBriefs.delete(key);
      throw err;
    });
    cachedBriefs.set(key, pending);
  }
  return pending;
}
