// 战后「雷达微操与视野自检」纯分析模块（严格客观自查指标，绝不做启发式反作弊定罪）。
// 直接复用回放场景（0xd1 0x00 实时雷达开关流）、1.3.0 单位规格与 3D/通视视野引擎。

import { isRadarActiveAt, sampleTrack, type ReplayScene, type SceneUnit } from "../replay/scene";
import { unitSpecById } from "../replay/unit-specs";
import {
  DEFAULT_VISIBILITY_RULES,
  estimateTeamVisibility,
  type TeamSide,
  type VisibilityTerrain,
} from "../replay/visibility";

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
  togglesPerMin: number;
  diedWithRadarOn: boolean;
  selfOwned: boolean;
}

export interface ReplaySelfAudit {
  team: TeamSide;
  observerPlayerId: number | null;
  hasRadarTelemetry: boolean;
  radarSummary: {
    platformCount: number;
    totalAliveSecs: number;
    totalRadarOnSecs: number;
    dutyCyclePct: number;
    totalToggles: number;
    togglesPerMin: number;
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
}

const FLAT_TERRAIN: VisibilityTerrain = {
  height: () => 0,
};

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
    const togglesPerMin = aliveSecs >= 15 ? Math.round((stats.toggles / (aliveSecs / 60)) * 10) / 10 : stats.toggles;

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

    // 按 0.5s 粒度复用全队视野快照，大对局也保持毫秒级完成
    const probeT = Math.max(0, Math.round((t - 0.5) * 2) / 2);
    let vis = visCache.get(probeT);
    if (!vis) {
      vis = estimateTeamVisibility(scene, terrain, team, probeT, undefined, {
        ...DEFAULT_VISIBILITY_RULES,
        assumeRadarWhenMissing: false,
      });
      visCache.set(probeT, vis);
    }

    const killerVis = vis.get(killer.id);
    if (killerVis && killerVis.state === "hidden") {
      let distanceM: number | null = null;
      if (sampleTrack(victim.track, probeT, posA) && sampleTrack(killer.track, probeT, posB)) {
        distanceM = Math.round(Math.hypot(posA.x - posB.x, posA.z - posB.z));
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

  const overallDutyPct = totalAliveSecs > 0
    ? Math.round((totalRadarOnSecs / totalAliveSecs) * 1000) / 10
    : 0;
  const overallTogglesPerMin = totalAliveSecs >= 15
    ? Math.round((totalToggles / (totalAliveSecs / 60)) * 10) / 10
    : totalToggles;
  const visionGapSharePct = totalFriendlyDeaths > 0
    ? Math.round((visionGapEvents.length / totalFriendlyDeaths) * 1000) / 10
    : 0;

  return {
    team,
    observerPlayerId,
    hasRadarTelemetry: scene.hasRadarTelemetry,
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
  };
}
