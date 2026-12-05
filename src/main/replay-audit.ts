// 战后「雷达微操与视野自检」纯分析模块（严格客观自查指标，绝不做启发式反作弊定罪）。
// 直接复用回放场景（0xd1 0x00 实时雷达开关流）、1.3.0 单位规格与 3D/通视视野引擎。

import { isRadarActiveAt, lowerBound, sampleTrack, type ReplayScene, type SceneUnit } from "../replay/scene";
import { FOW_CONFIG, unitSpecById } from "../replay/unit-specs";
import {
  DEFAULT_VISIBILITY_RULES,
  estimateTeamVisibility,
  type TeamSide,
  type VisibilityTerrain,
} from "../replay/visibility";
import { fetchMapIndex, matchMapIndexEntry, type RawMapInfo } from "../shared/map-brief";

export interface ReplayJumpTarget {
  t: number;
  unitId: number | null;
  visionTeam: TeamSide;
  seq: number;
}

export interface RadarOnDeathEvent {
  t: number;
  unitId: number;
  unitName: string;
  killerId: number | null;
  killerName: string;
  radarOnStreakSecs: number;
  selfOwned: boolean;
}

export interface VisionGapDeathEvent {
  t: number;
  unitId: number;
  unitName: string;
  cost: number | null;
  killerId: number;
  killerName: string;
  distanceM: number | null;
  selfOwned: boolean;
}

export interface RadarUnitMicroStat {
  unitId: number;
  unitName: string;
  aliveSecs: number;
  radarOnSecs: number;
  dutyCyclePct: number;
  toggles: number;
  /** 存活不足 15 秒时置 null，避免短时样本误标“/分”。 */
  togglesPerMin: number | null;
  diedWithRadarOn: boolean;
  selfOwned: boolean;
}

export type AuditTerrainMode = "heightfield" | "flat_approx";

export interface EfficiencyBucket {
  startSec: number;
  endSec: number;
  killValue: number;
  lossValue: number;
  netValue: number;
  killCount: number;
  lossCount: number;
}

export interface WorstWindow {
  startSec: number;
  endSec: number;
  killValue: number;
  lossValue: number;
  netValue: number;
  topLossUnitId: number | null;
  topLossUnitName: string | null;
  topLossCost: number;
  topLossT: number;
}

export interface HeavyLossEvent {
  t: number;
  unitId: number;
  unitName: string;
  cost: number;
  killerId: number | null;
  killerName: string;
  selfOwned: boolean;
}

export interface ReplaySelfAudit {
  team: TeamSide;
  observerPlayerId: number | null;
  hasRadarTelemetry: boolean;
  terrainMode: AuditTerrainMode;
  radarSummary: {
    platformCount: number;
    totalAliveSecs: number;
    totalRadarOnSecs: number;
    dutyCyclePct: number;
    totalToggles: number;
    togglesPerMin: number | null;
    radarOnDeaths: number;
  };
  radarUnits: RadarUnitMicroStat[];
  radarOnDeathEvents: RadarOnDeathEvent[];
  visionSummary: {
    totalFriendlyDeaths: number;
    visionGapDeaths: number;
    visionGapSharePct: number;
    reconUnitCount: number;
    reconUptimePct: number;
  };
  visionGapEvents: VisionGapDeathEvent[];
  efficiencyTimeline: EfficiencyBucket[];
  worstThreeMinWindow: WorstWindow | null;
  firstHeavyLoss: HeavyLossEvent | null;
}

const FLAT_TERRAIN: VisibilityTerrain = {
  height: () => 0,
};

const cachedAuditTerrains = new Map<string, Promise<VisibilityTerrain | null>>();

/** 轻量加载地图高度场供自检通视估算（仅加载 map.json + terrain-heights.bin，无需启动 Three.js）。 */
export function loadAuditTerrain(
  sceneMap: string | null | undefined,
  base = "/replay-maps",
): Promise<VisibilityTerrain | null> {
  if (!sceneMap) return Promise.resolve(null);
  const root = base.replace(/\/$/, "");
  const cacheKey = `${root}:${sceneMap.toLowerCase()}`;
  let pending = cachedAuditTerrains.get(cacheKey);
  if (!pending) {
    pending = (async () => {
      const index = await fetchMapIndex(root);
      const entry = matchMapIndexEntry(index, sceneMap);
      if (!entry) return null;
      const infoRes = await fetch(`${root}/${entry.slug}/map.json`);
      if (!infoRes.ok) return null;
      const info = (await infoRes.json()) as RawMapInfo;
      const h = info.heights;
      if (!h) return null;
      const binRes = await fetch(`${root}/${entry.slug}/terrain-heights.bin`);
      if (!binRes.ok) return null;
      const buf = await binRes.arrayBuffer();
      const raw = new Int16Array(buf);
      if (raw.length < h.cols * h.rows) return null;
      const [ox, oz] = h.origin;
      const { cols, rows, step, scale } = h;
      const terrain: VisibilityTerrain = {
        height(x: number, z: number): number {
          const fc = (x - ox) / step;
          const fr = (z - oz) / step;
          const c0 = Math.max(0, Math.min(cols - 1, Math.floor(fc)));
          const r0 = Math.max(0, Math.min(rows - 1, Math.floor(fr)));
          const c1 = Math.min(cols - 1, c0 + 1);
          const r1 = Math.min(rows - 1, r0 + 1);
          const tx = Math.max(0, Math.min(1, fc - c0));
          const tz = Math.max(0, Math.min(1, fr - r0));
          const h00 = raw[r0 * cols + c0] * scale;
          const h10 = raw[r0 * cols + c1] * scale;
          const h01 = raw[r1 * cols + c0] * scale;
          const h11 = raw[r1 * cols + c1] * scale;
          const top = h00 + (h10 - h00) * tx;
          const bot = h01 + (h11 - h01) * tx;
          return top + (bot - top) * tz;
        },
      };
      return terrain;
    })().catch(() => {
      cachedAuditTerrains.delete(cacheKey);
      return null;
    });
    cachedAuditTerrains.set(cacheKey, pending);
  }
  return pending;
}

/** 回溯长程导弹/炮弹发射时刻（最多 35s），避免因航时超过 6s 开火暴露窗而误报已点亮发射车为“盲区”。 */
function findKillerLaunchTime(scene: ReplayScene, killerId: number, victimId: number, deathT: number): number | null {
  let bestT: number | null = null;
  for (const m of scene.missiles) {
    if (m.born > deathT) break;
    if (m.source !== killerId) continue;
    const dt = deathT - m.born;
    if (dt < 1.5 || dt > 35) continue;
    if (m.target != null && m.target !== victimId) continue;
    if (m.end >= deathT - 2.5 && (bestT === null || m.born > bestT)) {
      bestT = m.born;
    }
  }
  if (bestT !== null) return bestT;

  const startIdx = lowerBound(scene.shots, deathT - 25, s => s.t);
  for (let i = startIdx; i < scene.shots.length && scene.shots[i].t <= deathT - 1.5; i++) {
    const s = scene.shots[i];
    if (s.shooter !== killerId) continue;
    if (s.target !== 0 && s.target !== victimId) continue;
    bestT = s.t;
  }
  return bestT;
}

function isRadarHardwareUnit(u: SceneUnit): boolean {
  if ((u.radar?.length ?? 0) > 0) return true;
  const spec = unitSpecById(u.unit);
  return !!spec?.isAirDefenseRadar;
}

function isReconUnit(u: SceneUnit): boolean {
  if (u.kind === "recon") return true;
  if (u.role === 32 || u.role === 33 || u.role === 70 || u.role === 100) return true;
  const spec = unitSpecById(u.unit);
  return !!spec && spec.opticsGround >= 2000;
}

/** 计算单位在 [born, endT] 区间内的雷达累计开机时长、开关次数及结束瞬间连续开机时长。 */
function integrateRadarTrack(
  u: SceneUnit,
  endT: number,
  hasTelemetry: boolean,
): { onSecs: number; toggles: number; onAtEnd: boolean; endStreakSecs: number } {
  const startT = Math.max(0, u.born);
  const stopT = Math.max(startT, endT);
  const track = u.radar;
  if (!hasTelemetry) {
    return { onSecs: 0, toggles: 0, onAtEnd: false, endStreakSecs: 0 };
  }
  if (!track || track.length < 2) {
    return { onSecs: 0, toggles: 0, onAtEnd: false, endStreakSecs: 0 };
  }

  let on = false; // Broken Arrow 雷达防空出生默认关闭 0
  let cursor = startT;
  let onSecs = 0;
  let toggles = 0;
  let lastOnStart: number | null = null;

  for (let i = 0; i + 1 < track.length; i += 2) {
    const t = track[i];
    const nextOn = track[i + 1] > 0;
    if (t > stopT) break;
    const clampedT = Math.max(cursor, t);
    if (on) {
      onSecs += clampedT - cursor;
    }
    if (nextOn !== on) {
      toggles++;
      on = nextOn;
      lastOnStart = on ? clampedT : null;
    }
    cursor = clampedT;
  }
  if (on && stopT > cursor) {
    onSecs += stopT - cursor;
  }
  const endStreakSecs = on && lastOnStart !== null ? Math.max(0, stopT - lastOnStart) : 0;
  return { onSecs, toggles, onAtEnd: on, endStreakSecs };
}

/**
 * 对单局回放做雷达微操与视野盲区自检（仅面向观战/己方阵营）。
 * @param scene 已准备好的回放场景（prepareScene 产物）
 * @param observerPlayerId 本机玩家 ID（缺省时按 alpha 阵营统计全队）
 * @param terrain 可选真实地形接口（未加载 3D 地图时退回平地通视近似）
 */
export function analyzeReplaySelfCoaching(
  scene: ReplayScene,
  observerPlayerId: number | null = null,
  terrain: VisibilityTerrain = FLAT_TERRAIN,
): ReplaySelfAudit {
  const playerTeam = new Map<number, TeamSide>(scene.players.map(p => [p.id, p.team]));
  const team: TeamSide = (observerPlayerId != null ? playerTeam.get(observerPlayerId) : null)
    ?? scene.players[0]?.team
    ?? "alpha";

  const matchEnd = Math.max(1, scene.duration);
  const friendlyUnits = scene.units.filter(u => playerTeam.get(u.player) === team);
  const selfHasUnits = observerPlayerId != null && friendlyUnits.some(u => u.player === observerPlayerId);
  // 若本机有出兵，则雷达微操指标优先聚焦本人（并在阵亡事件里保留自/队友区分）；否则统计整支友方队伍
  const focusUnits = selfHasUnits
    ? friendlyUnits.filter(u => u.player === observerPlayerId)
    : friendlyUnits;

  const killerByVictim = new Map<number, { t: number; killerId: number }>();
  for (const [t, killerId, victimId] of scene.deaths) {
    if (!killerByVictim.has(victimId)) {
      killerByVictim.set(victimId, { t, killerId });
    }
  }

  // 1. 雷达微操统计
  const radarUnits: RadarUnitMicroStat[] = [];
  const radarOnDeathEvents: RadarOnDeathEvent[] = [];
  let totalAliveSecs = 0;
  let totalRadarOnSecs = 0;
  let totalToggles = 0;

  for (const u of focusUnits) {
    if (!isRadarHardwareUnit(u)) continue;
    const endT = Math.min(matchEnd, u.death ?? u.end ?? matchEnd);
    const aliveSecs = Math.max(0, endT - Math.max(0, u.born));
    const stats = integrateRadarTrack(u, endT, scene.hasRadarTelemetry);
    const deathT = u.death;
    const diedWithRadarOn = deathT !== null
      && scene.hasRadarTelemetry
      && isRadarActiveAt(u, true, Math.max(u.born, deathT - 0.1), true, false);

    totalAliveSecs += aliveSecs;
    totalRadarOnSecs += stats.onSecs;
    totalToggles += stats.toggles;

    const dutyCyclePct = aliveSecs > 0 ? Math.round((stats.onSecs / aliveSecs) * 1000) / 10 : 0;
    const togglesPerMin = aliveSecs >= 15 ? Math.round((stats.toggles / (aliveSecs / 60)) * 10) / 10 : null;

    radarUnits.push({
      unitId: u.id,
      unitName: u.name,
      aliveSecs: Math.round(aliveSecs),
      radarOnSecs: Math.round(stats.onSecs),
      dutyCyclePct,
      toggles: stats.toggles,
      togglesPerMin,
      diedWithRadarOn,
      selfOwned: observerPlayerId != null && u.player === observerPlayerId,
    });

    if (diedWithRadarOn && u.death !== null) {
      const killInfo = killerByVictim.get(u.id);
      const killerUnit = killInfo ? scene.byId.get(killInfo.killerId) : undefined;
      radarOnDeathEvents.push({
        t: Math.round(u.death * 10) / 10,
        unitId: u.id,
        unitName: u.name,
        killerId: killInfo?.killerId ?? null,
        killerName: killerUnit?.name ?? "未知火力",
        radarOnStreakSecs: Math.round(stats.endStreakSecs),
        selfOwned: observerPlayerId != null && u.player === observerPlayerId,
      });
    }
  }

  radarUnits.sort((a, b) => Number(b.diedWithRadarOn) - Number(a.diedWithRadarOn) || b.radarOnSecs - a.radarOnSecs);
  radarOnDeathEvents.sort((a, b) => a.t - b.t);

  // 2. 侦察在场覆盖率（合并时间区间，避免多侦察叠加超 100%）
  const reconIntervals: [number, number][] = [];
  let reconUnitCount = 0;
  for (const u of focusUnits) {
    if (!isReconUnit(u)) continue;
    reconUnitCount++;
    const start = Math.max(0, u.born);
    const end = Math.min(matchEnd, u.death ?? u.end ?? matchEnd);
    if (end > start) reconIntervals.push([start, end]);
  }
  reconIntervals.sort((a, b) => a[0] - b[0]);
  let reconCoveredSecs = 0;
  let curStart = -1;
  let curEnd = -1;
  for (const [s, e] of reconIntervals) {
    if (s > curEnd) {
      if (curEnd > curStart) reconCoveredSecs += curEnd - curStart;
      curStart = s;
      curEnd = e;
    } else if (e > curEnd) {
      curEnd = e;
    }
  }
  if (curEnd > curStart) reconCoveredSecs += curEnd - curStart;
  const reconUptimePct = Math.min(100, Math.round((reconCoveredSecs / matchEnd) * 1000) / 10);

  // 3. 视野盲区阵亡（被友方未点亮的敌方单位击毁）
  const visionGapEvents: VisionGapDeathEvent[] = [];
  let totalFriendlyDeaths = 0;
  const visCache = new Map<number, ReturnType<typeof estimateTeamVisibility>>();
  const posA = { x: 0, y: 0, z: 0 };
  const posB = { x: 0, y: 0, z: 0 };

  for (const [t, killerId, victimId] of scene.deaths) {
    const victim = scene.byId.get(victimId);
    if (!victim) continue;
    if (playerTeam.get(victim.player) !== team) continue;
    if (selfHasUnits && victim.player !== observerPlayerId) continue;
    totalFriendlyDeaths++;

    const killer = scene.byId.get(killerId);
    if (!killer || playerTeam.get(killer.player) === team) continue;

    // 按 0.5s 粒度复用全队视野快照；对长程弹药同时核对发射窗口（避免航时 >6s 过期误判）
    const getVisAt = (rawT: number) => {
      const probeT = Math.max(0, Math.round(rawT * 2) / 2);
      let vis = visCache.get(probeT);
      if (!vis) {
        vis = estimateTeamVisibility(scene, terrain, team, probeT, undefined, {
          ...DEFAULT_VISIBILITY_RULES,
          assumeRadarWhenMissing: false,
        });
        visCache.set(probeT, vis);
      }
      return { probeT, vis };
    };

    const impactCheck = getVisAt(t - 0.5);
    const impactVis = impactCheck.vis.get(killer.id);
    const launchT = findKillerLaunchTime(scene, killer.id, victim.id, t);
    let spottedAtLaunch = false;
    if (launchT !== null) {
      const launchVis = getVisAt(launchT + 0.25).vis.get(killer.id);
      if (launchVis && launchVis.state !== "hidden") {
        spottedAtLaunch = true;
      }
    }

    if (impactVis && impactVis.state === "hidden" && !spottedAtLaunch) {
      const sampleT = launchT !== null ? launchT : impactCheck.probeT;
      let distanceM: number | null = null;
      if (sampleTrack(victim.track, sampleT, posA) && sampleTrack(killer.track, sampleT, posB)) {
        // 严格对齐 1 wu = 2 UI m（FOW_CONFIG.worldToDisplayScale = 2.0）
        distanceM = Math.round(Math.hypot(posA.x - posB.x, posA.z - posB.z) * FOW_CONFIG.worldToDisplayScale);
      }
      visionGapEvents.push({
        t: Math.round(t * 10) / 10,
        unitId: victim.id,
        unitName: victim.name,
        cost: victim.cost,
        killerId: killer.id,
        killerName: killer.name,
        distanceM,
        selfOwned: observerPlayerId != null && victim.player === observerPlayerId,
      });
    }
  }
  visionGapEvents.sort((a, b) => a.t - b.t);

  // 4. 30 秒分桶净效率时间线、最亏 3 分钟窗口（连续 6 桶 = 180s）与首次重损（单车 >= 200 分）
  const BUCKET_SECS = 30;
  const HEAVY_LOSS_COST = 200;
  const bucketCount = Math.max(1, Math.ceil(matchEnd / BUCKET_SECS));
  const efficiencyTimeline: EfficiencyBucket[] = Array.from({ length: bucketCount }, (_, i) => ({
    startSec: i * BUCKET_SECS,
    endSec: Math.min(Math.ceil(matchEnd), (i + 1) * BUCKET_SECS),
    killValue: 0,
    lossValue: 0,
    netValue: 0,
    killCount: 0,
    lossCount: 0,
  }));

  const unitCost = (u: SceneUnit): number => {
    if (u.cost != null && u.cost > 0) return Math.round(u.cost);
    const spec = unitSpecById(u.unit);
    return spec && spec.cost > 0 ? Math.round(spec.cost) : 0;
  };
  const inFocus = (playerId: number): boolean =>
    playerTeam.get(playerId) === team && (!selfHasUnits || playerId === observerPlayerId);

  const friendlyLosses: { t: number; unitId: number; unitName: string; cost: number; killerId: number | null; killerName: string; selfOwned: boolean }[] = [];
  for (const [t, killerId, victimId] of scene.deaths) {
    const victim = scene.byId.get(victimId);
    if (!victim) continue;
    const killer = scene.byId.get(killerId);
    const bi = Math.max(0, Math.min(bucketCount - 1, Math.floor(Math.max(0, t) / BUCKET_SECS)));
    const cost = unitCost(victim);

    if (inFocus(victim.player)) {
      efficiencyTimeline[bi].lossValue += cost;
      efficiencyTimeline[bi].lossCount += 1;
      friendlyLosses.push({
        t: Math.round(t * 10) / 10,
        unitId: victim.id,
        unitName: victim.name,
        cost,
        killerId: killer ? killer.id : null,
        killerName: killer?.name ?? "未知火力",
        selfOwned: observerPlayerId != null && victim.player === observerPlayerId,
      });
    } else if (killer && inFocus(killer.player) && playerTeam.get(victim.player) !== team) {
      efficiencyTimeline[bi].killValue += cost;
      efficiencyTimeline[bi].killCount += 1;
    }
  }

  for (const b of efficiencyTimeline) {
    b.netValue = b.killValue - b.lossValue;
  }
  friendlyLosses.sort((a, b) => a.t - b.t);

  const firstHeavyLoss: HeavyLossEvent | null = friendlyLosses.find(e => e.cost >= HEAVY_LOSS_COST) ?? null;

  const winBuckets = Math.min(6, efficiencyTimeline.length);
  let worstThreeMinWindow: WorstWindow | null = null;
  for (let startIdx = 0; startIdx + winBuckets <= efficiencyTimeline.length; startIdx++) {
    let killValue = 0;
    let lossValue = 0;
    for (let k = 0; k < winBuckets; k++) {
      killValue += efficiencyTimeline[startIdx + k].killValue;
      lossValue += efficiencyTimeline[startIdx + k].lossValue;
    }
    const netValue = killValue - lossValue;
    if (netValue >= 0) continue;
    if (
      !worstThreeMinWindow
      || netValue < worstThreeMinWindow.netValue
      || (netValue === worstThreeMinWindow.netValue && lossValue > worstThreeMinWindow.lossValue)
    ) {
      const startSec = efficiencyTimeline[startIdx].startSec;
      const endSec = efficiencyTimeline[startIdx + winBuckets - 1].endSec;
      const topLoss = friendlyLosses
        .filter(e => e.t >= startSec && e.t <= endSec)
        .sort((a, b) => b.cost - a.cost || a.t - b.t)[0];
      worstThreeMinWindow = {
        startSec,
        endSec,
        killValue,
        lossValue,
        netValue,
        topLossUnitId: topLoss?.unitId ?? null,
        topLossUnitName: topLoss?.unitName ?? null,
        topLossCost: topLoss?.cost ?? 0,
        topLossT: topLoss?.t ?? startSec,
      };
    }
  }

  const overallDutyPct = totalAliveSecs > 0
    ? Math.round((totalRadarOnSecs / totalAliveSecs) * 1000) / 10
    : 0;
  const overallTogglesPerMin = totalAliveSecs >= 15
    ? Math.round((totalToggles / (totalAliveSecs / 60)) * 10) / 10
    : null;
  const visionGapSharePct = totalFriendlyDeaths > 0
    ? Math.round((visionGapEvents.length / totalFriendlyDeaths) * 1000) / 10
    : 0;

  return {
    team,
    observerPlayerId,
    hasRadarTelemetry: scene.hasRadarTelemetry,
    terrainMode: terrain === FLAT_TERRAIN ? "flat_approx" : "heightfield",
    radarSummary: {
      platformCount: radarUnits.length,
      totalAliveSecs: Math.round(totalAliveSecs),
      totalRadarOnSecs: Math.round(totalRadarOnSecs),
      dutyCyclePct: overallDutyPct,
      totalToggles,
      togglesPerMin: overallTogglesPerMin,
      radarOnDeaths: radarOnDeathEvents.length,
    },
    radarUnits,
    radarOnDeathEvents,
    visionSummary: {
      totalFriendlyDeaths,
      visionGapDeaths: visionGapEvents.length,
      visionGapSharePct,
      reconUnitCount,
      reconUptimePct,
    },
    visionGapEvents,
    efficiencyTimeline,
    worstThreeMinWindow,
    firstHeavyLoss,
  };
}
