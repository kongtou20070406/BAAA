import bank from "../replay-soundbank/bank.json";
import { lowerBound, sampleTrack, shotFlight, type Point3, type ReplayScene, type SceneAmmo, type SceneMissile, type SceneUnit } from "./scene";

export type Cue = keyof typeof bank.clips;
export type SoundEvent = { at: number; cue: Cue; position: Point3 | null; unit: number; gain: number };
type Position = (unit: SceneUnit, time: number, out: Point3) => boolean;
const nuclearAmmo = new Set(bank.nuclear);

/** 统一核弹弹药判定：供 3D 核爆视觉（playback.ts）与核爆音效（sound-events.ts）共同复用。 */
export function isNuclearAmmo(id: number, ammo?: Pick<SceneAmmo, "name">): boolean {
  return nuclearAmmo.has(id) || /\b(nuke|nuclear)\b/i.test(ammo?.name ?? "");
}

/**
 * 统一核导弹实爆判定（避免 25–45m 空爆或高空拦截时音画分裂）：
 * - 末段沿下降速度外推至贴地 45 wu 内视为触地/低空实爆；
 * - 或在 [m.end - 0.6s, m.end + 0.8s] 窗口内 2D 水平 360 wu 内出现阵亡视为实爆；
 * - 高空（> 45 wu AGL）贴目标被防空拦截且无阵亡时不触发核爆。
 */
export function isNuclearMissileDetonation(
  scene: ReplayScene,
  m: SceneMissile,
  endRaw: Point3,
  rawGroundY: number,
  tempPos: Point3 = { x: 0, y: 0, z: 0 },
): boolean {
  let terminalY = endRaw.y;
  const i = m.track.length - 4;
  if (i >= 4 && m.track[i] > m.track[i - 4]) {
    const dt = Math.min(0.25, Math.max(0, m.end - m.track[i]));
    terminalY += Math.min(0, m.track[i + 2] - m.track[i - 2]) * dt / (m.track[i] - m.track[i - 4]);
  }
  if (terminalY < rawGroundY + 45) return true;
  const deaths = scene.deaths;
  for (let k = lowerBound(deaths, m.end - 0.6, d => d[0]); k < deaths.length && deaths[k][0] <= m.end + 0.8; k++) {
    const u = scene.byId.get(deaths[k][2]);
    if (u && sampleTrack(u.track, deaths[k][0], tempPos) && Math.hypot(tempPos.x - endRaw.x, tempPos.z - endRaw.z) < 360) {
      return true;
    }
  }
  return false;
}

function blastCue(id: number, ammo?: SceneAmmo) {
  if (isNuclearAmmo(id, ammo)) return "nuclear";
  return ammo?.kind === "bomb" ? "bomb" : null;
}
const weapons = {
  machineGun: new Set(bank.ammo.machineGun), autocannon: new Set(bank.ammo.autocannon),
  mortar: new Set(bank.ammo.mortar), mainGun: new Set(bank.ammo.mainGun), artillery: new Set(bank.ammo.artillery),
};

/** 弹种给出弹道；同口径的步枪、机枪和榴弹用游戏武器预设进一步区分。 */
export function firingCue(id: number, ammo: SceneAmmo): Cue | null {
  switch (ammo.kind) {
    case "bullet": return weapons.machineGun.has(id) ? "machineGun" : "rifle";
    case "rocket": case "missile": return "launch";
    case "bomb": return null;
    case "indirect": return ammo.trajectory === 40 ? "launch" : ammo.trajectory === 30 ? "mortar" : "artillery";
    case "shell": {
      if (weapons.mortar.has(id)) return "mortar";
      if (weapons.mainGun.has(id)) return "mainGun";
      if (weapons.artillery.has(id)) return "artillery";
      if (weapons.autocannon.has(id)) return "autocannon";
      const caliber = ammo.name.match(/\b(\d+(?:\.\d+)?)\s*(?:[x×]\s*\d+\s*)?mm\b/i);
      return caliber && Number(caliber[1]) >= 75 ? "mainGun" : "autocannon";
    }
  }
}

/** 一场生成一次。共享画面的地形高度、示意弹道和导弹轨迹，跳播时可直接二分定位。 */
export function soundEvents(scene: ReplayScene, position: Position, ground: (x: number, z: number) => number) {
  const events: SoundEvent[] = [];
  const deathTime = new Map(scene.deaths.map(([at, , victim]) => [victim, at]));
  const missiles = new Map<string, SceneMissile[]>();
  const matched = new Set<number>();
  function impact(at: number, pos: Point3, victim: number, cue: Cue, gain: number) {
    if (cue !== "bomb" && cue !== "nuclear" && victim && Math.abs((deathTime.get(victim) ?? Infinity) - at) <= 0.55) return;
    events.push({ at, position: pos, unit: victim, cue, gain });
  }
  for (const m of scene.missiles) {
    const key = m.source + "/" + m.ammo;
    const group = missiles.get(key);
    if (group) group.push(m); else missiles.set(key, [m]);
    const from = { x: m.track[1], y: m.track[2], z: m.track[3] };
    sampleTrack(m.track, m.born, from);
    const ammo = scene.ammo.get(m.ammo);
    if (ammo?.kind !== "bomb") events.push({ at: m.born, cue: "launch", position: from, unit: m.source ?? 0, gain: 1 });
    const end = { ...from };
    if (!sampleTrack(m.track, m.end, end)) continue;
    const target = m.target ? scene.byId.get(m.target) : undefined;
    const p = { ...end };
    const nearTarget = target && m.end >= target.born && m.end <= Math.min(target.death ?? Infinity, target.end ?? Infinity) + .55
      && position(target, m.end, p) && Math.hypot(p.x - end.x, p.y - end.y, p.z - end.z) < 36;
    const blast = blastCue(m.ammo, ammo);
    const terrainY = ground(end.x, end.z);
    let cue: Cue;
    if (blast === "nuclear") {
      cue = isNuclearMissileDetonation(scene, m, end, terrainY, p) ? "nuclear" : nearTarget ? "hit" : "airburst";
    } else {
      let terminalY = end.y;
      const i = m.track.length - 4;
      if (blast && i >= 4 && m.track[i] > m.track[i - 4]) {
        const dt = Math.min(.25, Math.max(0, m.end - m.track[i]));
        terminalY += Math.min(0, m.track[i + 2] - m.track[i - 2]) * dt / (m.track[i] - m.track[i - 4]);
      }
      const landed = terminalY < terrainY + 25;
      cue = blast && (nearTarget || landed) ? blast : nearTarget ? "hit" : landed ? "ground" : "airburst";
    }
    impact(m.end, end, nearTarget ? target.id : 0, cue, 1);
  }
  for (const shot of scene.shots) {
    const ammo = scene.ammo.get(shot.ammo), shooter = scene.byId.get(shot.shooter);
    if (!ammo || !shooter) continue;
    // 部分来源会同时给出开火与导弹实体。按同一射手、弹药、相容目标和发射时刻一对一配对。
    const group = missiles.get(shot.shooter + "/" + shot.ammo);
    if (group) {
      let closest: SceneMissile | undefined;
      for (let i = lowerBound(group, shot.t - 0.30, m => m.born); i < group.length && group[i].born <= shot.t + 0.30; i++) {
        const m = group[i];
        if (matched.has(m.id) || (m.target && shot.target && m.target !== shot.target)) continue;
        if (!closest || Math.abs(m.born - shot.t) < Math.abs(closest.born - shot.t)) closest = m;
      }
      if (closest) { matched.add(closest.id); continue; }
    }
    const cue = firingCue(shot.ammo, ammo);
    const p = { x: 0, y: 0, z: 0 };
    if (cue && position(shooter, shot.t, p)) {
      events.push({ at: shot.t, cue, position: p, unit: shooter.id, gain: ammo.kind === "rocket" ? .80 : 1 });
    }
    if (ammo.kind === "bullet") continue;
    const flight = shotFlight(scene, shot, position, ground);
    if (!flight) continue;
    const quiet = /smoke|illumination/i.test(ammo.name) || cue === "autocannon" || cue === "mortar";
    const target = scene.byId.get(shot.target);
    // 有目标的示意弹道只表达画面上的接触。它不提供伤害或击穿确认。
    const arrival = shot.t + flight.duration;
    const present = target && arrival <= Math.min(target.death ?? Infinity, target.end ?? Infinity) + .55;
    impact(arrival, flight.to, present ? target.id : 0,
      blastCue(shot.ammo, ammo) ?? (present ? "hit" : target?.air ? "airburst" : "ground"), quiet ? .43 : ammo.kind === "bomb" ? 1 : .90);
  }
  for (const [at, , victim] of scene.deaths) {
    const u = scene.byId.get(victim), p = { x: 0, y: 0, z: 0 };
    if (u && position(u, at, p)) events.push({ at, cue: "destroy", position: p, unit: victim, gain: u.foot ? .52 : 1 });
  }
  for (const c of scene.control) {
    if (c.owner) events.push({ at: c.t, cue: "capture", position: null, unit: 0, gain: 1 });
  }
  return events.sort((a, b) => a.at - b.at);
}
