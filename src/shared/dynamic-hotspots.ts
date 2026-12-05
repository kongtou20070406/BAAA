import {
  TERRAIN_CLASS, TRAVEL_SPEEDS_MPS, type MapBrief, type ObjectiveBrief, type PerspectiveSide,
} from "./map-brief";

export type ObjectiveOwner = "ally" | "enemy" | "neutral";
export type ObjectiveStates = Partial<Record<number, ObjectiveOwner>>;
export type HotspotPhase = 1 | 2 | 3;
export type DynamicHotspotKind = "own_recon" | "own_aa" | "enemy_recon" | "enemy_aa" | "capture_priority";

export interface DynamicHotspot {
  id: string;
  kind: DynamicHotspotKind;
  label: string;
  tag?: string;
  x: number;
  z: number;
  priority: number;
  objectiveUid?: number;
  etaSecs?: number;
  starSwing?: number;
}

export interface DynamicHotspotInput {
  brief: MapBrief;
  phase: HotspotPhase;
  phaseRemainingSecs: number | null;
  perspectiveSide: PerspectiveSide;
  enemySide: PerspectiveSide;
  /** Ownership and conquest scores are already relative to perspectiveSide. */
  objectiveStates: ObjectiveStates;
  ownConquest?: number;
  enemyConquest?: number;
  /** HUD zone totals in perspective order, usable with sparse UID evidence. */
  ownZones?: number;
  enemyZones?: number;
}

function ownerOf(value: unknown): ObjectiveOwner | undefined {
  if (value === "ally" || value === "own") return "ally";
  if (value === "enemy" || value === "neutral") return value;
}

/** Use only explicit UID evidence. Grouped HUD dots have no objective identity. */
export function objectiveOwnership(brief: MapBrief, battle: unknown, flipped = false): ObjectiveStates {
  const hud = battle as { objectiveStates?: unknown } | null | undefined;
  const raw = hud?.objectiveStates;
  if (!raw || typeof raw !== "object") return {};

  const known = new Set(brief.objectives.map(o => o.uid));
  const result: ObjectiveStates = {};
  const seen = new Set<number>();
  function add(uid: unknown, value: unknown) {
    if (typeof uid !== "number" || !known.has(uid)) return;
    if (seen.has(uid)) {
      delete result[uid];
      return;
    }
    seen.add(uid);
    const owner = ownerOf(value);
    if (owner) result[uid] = flipped && owner !== "neutral" ? (owner === "ally" ? "enemy" : "ally") : owner;
  }
  if (!Array.isArray(raw)) {
    for (const [uid, state] of Object.entries(raw)) add(Number(uid), state);
  } else {
    for (const slot of raw) {
      if (slot && typeof slot === "object") add(slot.objectiveUid ?? slot.uid, slot.owner ?? slot.state);
    }
  }
  return result;
}

type Point = { x: number; z: number };
const center = (o: ObjectiveBrief): Point => ({ x: o.cx, z: o.cz });
const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.z - b.z);
const offset = (p: Point, direction: Point, amount: number): Point =>
  ({ x: p.x + direction.x * amount, z: p.z + direction.z * amount });
const along = (p: Point, origin: Point, direction: Point) =>
  (p.x - origin.x) * direction.x + (p.z - origin.z) * direction.z;

function direction(from: Point, to: Point): Point {
  const length = distance(from, to);
  return length ? { x: (to.x - from.x) / length, z: (to.z - from.z) / length } : { x: 0, z: 0 };
}

function nearest<T extends Point>(point: Point, candidates: readonly T[]): T | undefined {
  return candidates.reduce<T | undefined>((best, candidate) =>
    !best || distance(point, candidate) < distance(point, best) ? candidate : best, undefined);
}

function terrainAt(brief: MapBrief, { x, z }: Point) {
  const { xmin, xmax, zmin, zmax } = brief.bounds;
  const { cols, rows, cover, elevNorm } = brief.miniMap;
  const col = Math.floor((x - xmin) / (xmax - xmin) * cols);
  const row = Math.floor((z - zmin) / (zmax - zmin) * rows);
  if (col < 0 || col >= cols || row < 0 || row >= rows) return { cover: 0, elevation: 0.5 };
  const index = row * cols + col;
  return { cover: cover[index], elevation: elevNorm[index] ?? 0.5 };
}

function adjacentCover(brief: MapBrief, p: Point) {
  const { xmin, xmax, zmin, zmax } = brief.bounds;
  const { cols, rows, cover } = brief.miniMap;
  const width = (xmax - xmin) / cols;
  const height = (zmax - zmin) / rows;
  const radius = 150;
  let road = Infinity;
  let forest = Infinity;
  let clearing = false;
  for (let row = Math.max(0, Math.floor((p.z - radius - zmin) / height));
    row < rows && zmin + row * height <= p.z + radius; row++) {
    for (let col = Math.max(0, Math.floor((p.x - radius - xmin) / width));
      col < cols && xmin + col * width <= p.x + radius; col++) {
      const dx = Math.max(0, Math.abs(p.x - (xmin + (col + 0.5) * width)) - width / 2);
      const dz = Math.max(0, Math.abs(p.z - (zmin + (row + 0.5) * height)) - height / 2);
      const d = Math.hypot(dx, dz);
      if (d > radius) continue;
      const cls = cover[row * cols + col];
      if (cls === TERRAIN_CLASS.road || cls === TERRAIN_CLASS.runway) road = Math.min(road, d);
      if (cls === TERRAIN_CLASS.forest) forest = Math.min(forest, d);
      if (cls !== TERRAIN_CLASS.forest && cls !== TERRAIN_CLASS.water && cls !== 0) clearing = true;
    }
  }
  return { road: Math.max(0, 1 - road / radius), forestEdge: clearing ? Math.max(0, 1 - forest / radius) : 0 };
}

function insideObjective(brief: MapBrief, p: Point, o: ObjectiveBrief): boolean {
  const { xmin, xmax, zmin, zmax } = brief.bounds;
  const x = (p.x - xmin) / (xmax - xmin);
  const z = (p.z - zmin) / (zmax - zmin);
  const polygon = o.outlineNorm;
  if (polygon.length < 3) return distance(p, center(o)) <= o.radiusM;
  let inside = false;
  for (let i = 0, j = polygon.length - 1; i < polygon.length; j = i++) {
    const [ax, az] = polygon[i];
    const [bx, bz] = polygon[j];
    if ((az > z) !== (bz > z) && x < (bx - ax) * (z - az) / (bz - az) + ax) inside = !inside;
  }
  return inside;
}

function safePosition(brief: MapBrief, p: Point) {
  const { xmin, xmax, zmin, zmax } = brief.bounds;
  return p.x >= xmin + 140 && p.x <= xmax - 140 && p.z >= zmin + 140 && p.z <= zmax - 140
    && terrainAt(brief, p).cover !== TERRAIN_CLASS.water
    && !brief.objectives.some(o => insideObjective(brief, p, o));
}

function sideOrigin(brief: MapBrief, side: PerspectiveSide): Point | undefined {
  const spawn = brief.sideSpawns?.[side];
  if (spawn) return { x: spawn[0], z: spawn[1] };
  const priors = brief.priorsBySide[side];
  if (!priors.length) return;
  return {
    x: priors.reduce((sum, p) => sum + p.x, 0) / priors.length,
    z: priors.reduce((sum, p) => sum + p.z, 0) / priors.length,
  };
}

function rearEdge(brief: MapBrief, origin: Point, opposite: Point): Point | undefined {
  const { xmin, xmax, zmin, zmax } = brief.bounds;
  const dx = origin.x - opposite.x;
  const dz = origin.z - opposite.z;
  if (!dx && !dz) return;
  const t = Math.min(dx ? ((dx > 0 ? xmax : xmin) - origin.x) / dx : Infinity,
    dz ? ((dz > 0 ? zmax : zmin) - origin.z) / dz : Infinity);
  return { x: origin.x + t * dx, z: origin.z + t * dz };
}

function ownHotspots(input: DynamicHotspotInput): DynamicHotspot[] {
  const { brief, phase, perspectiveSide, enemySide, objectiveStates } = input;
  const origin = sideOrigin(brief, perspectiveSide);
  const other = sideOrigin(brief, enemySide);
  const held = brief.objectives.filter(o => objectiveStates[o.uid] === "ally").map(center);
  const contested = brief.objectives
    .filter(o => objectiveStates[o.uid] === "neutral" || objectiveStates[o.uid] === "enemy").map(center);
  const available = brief.objectives.filter(o => objectiveStates[o.uid] !== "enemy").map(center);
  const opening = origin && other
    ? available.filter(p => distance(p, origin) <= distance(p, other) + 250) : available;
  const openingTargets = opening.length ? opening : available;
  const frontTargets = contested.length ? contested : other ? [other] : [];
  const hasFront = phase !== 1 && held.length > 0 && frontTargets.length > 0;
  // Only held points nearest an opposing or neutral sector form the friendly border.
  const border = hasFront ? new Set(frontTargets.map(front => nearest(front, held)!)) : new Set<Point>();
  const lines = hasFront
    ? [...border].map(base => ({ base, front: nearest(base, frontTargets)! }))
    : openingTargets.map(front => ({ base: front, front }));

  return [...brief.priorsBySide[perspectiveSide], ...brief.anchors].flatMap((anchor): DynamicHotspot[] => {
    if (anchor.kind === "ambush" || objectiveStates[anchor.objectiveUid] === "enemy"
      || !safePosition(brief, anchor)) return [];
    const recon = anchor.kind === "recon";
    const fits = lines.flatMap(({ base, front }) => {
      const heading = hasFront ? direction(base, front) : origin ? direction(origin, front) : { x: 0, z: 0 };
      if (hasFront && recon && (along(anchor, base, heading) < 0 || distance(anchor, base) > 1000)) return [];
      const centroid = hasFront ? offset(base, heading, Math.min(220, distance(base, front) * 0.3)) : base;
      if (!recon && along(anchor, centroid, heading) > 0) return [];
      const ideal = recon
        ? hasFront ? offset(base, heading, Math.min(phase === 2 ? 390 : 180, distance(base, front) * 0.65))
          : offset(front, heading, -220)
        : offset(centroid, heading, -(phase === 1 ? 520 : phase === 2 ? 460 : 720));
      const forwardBonus = !hasFront && recon && origin && other
        ? Math.max(-3, Math.min(3, (distance(front, origin) - distance(front, other)) / 400)) : 0;
      return [8 / (1 + distance(anchor, ideal) / 180) + forwardBonus];
    });
    if (lines.length && !fits.length) return [];
    const terrain = terrainAt(brief, anchor);
    const nearby = adjacentCover(brief, anchor);
    const road = nearby.road > 0 || /贴路|道路|路侧/.test(anchor.coverTag);
    const forest = nearby.forestEdge > 0 || /林/.test(anchor.coverTag) || terrain.cover === TERRAIN_CLASS.forest;
    const label = recon
      ? forest ? "侦察 · 林缘"
        : /高于|高地/.test(anchor.coverTag) || (anchor.deltaElevM ?? 0) > 0 || terrain.elevation >= 0.65
          ? "侦察 · 高地" : "侦察 · 路侧"
      : road ? "防空伞 · 贴路" : "防空 · 林缘";
    return [{
      id: `dynamic-${anchor.id}`, kind: recon ? "own_recon" : "own_aa", label,
      x: anchor.x, z: anchor.z, objectiveUid: anchor.objectiveUid,
      priority: 70 + Math.max(0, ...fits) + (recon ? terrain.elevation : nearby.road + nearby.forestEdge)
        + (anchor.priorScore === undefined ? 0 : 2 + Math.atan(anchor.priorScore))
        + ((phase === 1) === recon ? 2 : 0),
    }];
  });
}

function enemyHotspots(input: DynamicHotspotInput, early: boolean): DynamicHotspot[] {
  const { brief, enemySide, perspectiveSide, objectiveStates } = input;
  const origin = sideOrigin(brief, enemySide);
  const opposite = sideOrigin(brief, perspectiveSide);
  if (!origin || !opposite || distance(origin, opposite) < 1) return [];
  const held = brief.objectives.filter(o => objectiveStates[o.uid] === "enemy");
  const edge = rearEdge(brief, origin, opposite);
  const sources = held.length ? held.map(o => ({ point: center(o), objective: o }))
    : edge ? [{ point: edge, objective: undefined }] : [];
  const enemyPriors = brief.priorsBySide[enemySide];
  const frontTargets = brief.objectives
    .filter(o => objectiveStates[o.uid] === "ally" || objectiveStates[o.uid] === "neutral").map(center);
  const bases = brief.objectives.map(o => ({ ...center(o), uid: o.uid }));
  const results: DynamicHotspot[] = [];
  for (const [sourceIndex, { point, objective }] of sources.entries()) {
    const facingOpposite = direction(origin, opposite);
    const opposingSector = frontTargets.filter(target => along(target, point, facingOpposite) > 0);
    const front = direction(point, (objective && nearest(point, opposingSector)) || opposite);
    const rear = direction(opposite, origin);
    for (const kind of ["enemy_recon", "enemy_aa"] as const) {
      const recon = kind === "enemy_recon";
      const heading = objective && !recon ? rear : front;
      const angle = Math.atan2(heading.z, heading.x);
      const radii = recon ? [300, 181, 240, 360, 419] : [625, 451, 550, 725, 799];
      const priors = enemyPriors.filter(p => p.kind === (recon ? "recon" : "sam_supply"));
      const candidates: Point[] = [...priors];
      for (const radius of radii) {
        for (const turn of [0, -0.35, 0.35, -0.7, 0.7]) {
          candidates.push(offset(point, { x: Math.cos(angle + turn), z: Math.sin(angle + turn) }, radius));
        }
      }
      for (const candidate of candidates) {
        const radius = distance(candidate, point);
        const facing = along(candidate, point, heading) / radius;
        if (radius < (recon ? 180 : 450) || radius > (recon ? 420 : 800) || facing < 0.35
          || !safePosition(brief, candidate)) continue;
        if (!objective && distance(candidate, opposite) < distance(candidate, origin)) continue;
        const closest = nearest(candidate, bases);
        if (closest && objectiveStates[closest.uid] === "ally") continue;
        const terrain = terrainAt(brief, candidate);
        const neighborhood = adjacentCover(brief, candidate);
        const priorFit = Math.max(0, ...priors.map((p, rank) => (2.4 - rank * 0.15) *
          Math.max(0, 1 - distance(p, candidate) / 250)));
        const coverFit = recon ? terrain.elevation + neighborhood.forestEdge
          : 1 - terrain.elevation + 2 * neighborhood.road + 1.5 * neighborhood.forestEdge;
        const score = priorFit + coverFit + facing - Math.abs(radius - radii[0]) / 400;
        results.push({
          x: candidate.x, z: candidate.z,
          id: `${kind}-${objective?.uid ?? "edge"}-${candidate.x.toFixed(2)}-${candidate.z.toFixed(2)}`,
          kind,
          label: recon ? "敌眼位?" : "敌防空?",
          objectiveUid: objective?.uid,
          priority: (early === recon ? 55 : 50) + score - sourceIndex * 0.001,
        });
      }
    }
  }
  return results;
}

// Mirror the HUD's per-second conquest rule. 200 points per star, capped at three.
function conquestAfter(score: number, lead: number, seconds: number): number {
  lead = Math.max(0, lead);
  const target = 200 * lead;
  for (let i = 0; i < seconds; i++) {
    const delta = score < target ? lead - Math.floor(score / 200) : lead - Math.ceil(score / 200);
    const next = Math.max(0, Math.min(600, score + delta));
    if (next === score) break;
    score = next;
  }
  return score;
}

function captureHotspots(input: DynamicHotspotInput, remaining: number): DynamicHotspot[] {
  const { brief, perspectiveSide, objectiveStates, ownConquest, enemyConquest, ownZones, enemyZones } = input;
  if (remaining <= 0) return [];
  const allied = brief.objectives.filter(o => objectiveStates[o.uid] === "ally");
  const hostile = brief.objectives.filter(o => objectiveStates[o.uid] === "enemy").length;
  const neutral = brief.objectives.filter(o => objectiveStates[o.uid] === "neutral").length;
  const capacity = brief.objectives.length - neutral;
  const complete = allied.length + hostile === capacity;
  const lead = complete ? allied.length - hostile
    : ownZones != null && enemyZones != null && Number.isInteger(ownZones) && Number.isInteger(enemyZones)
      && ownZones >= allied.length && enemyZones >= hostile && ownZones + enemyZones <= capacity
      ? ownZones - enemyZones : undefined;
  const origin = sideOrigin(brief, perspectiveSide);
  const starts = [...allied.map(center), ...(origin ? [origin] : [])];
  const scored = typeof ownConquest === "number" && Number.isFinite(ownConquest)
    && typeof enemyConquest === "number" && Number.isFinite(enemyConquest);
  const own = scored ? Math.max(0, Math.min(600, Math.trunc(ownConquest))) : 0;
  const enemy = scored ? Math.max(0, Math.min(600, Math.trunc(enemyConquest))) : 0;
  const netStars = (a: number, b: number) => Math.floor(a / 200) - Math.floor(b / 200);
  return brief.objectives.flatMap((o): DynamicHotspot[] => {
    const owner = objectiveStates[o.uid];
    if ((owner !== "neutral" && owner !== "enemy") || !starts.length) return [];
    const travel = Math.min(...starts.map(p => distance(p, center(o)))) / TRAVEL_SPEEDS_MPS.tracked;
    const etaSecs = Math.ceil(travel) + 15; // Allow time to secure the point after arrival.
    if (etaSecs >= remaining) return [];
    const leadGain = owner === "enemy" ? 2 : 1;
    const rest = remaining - etaSecs;
    const starSwing = scored && lead !== undefined ? netStars(
      conquestAfter(conquestAfter(own, lead, etaSecs), lead + leadGain, rest),
      conquestAfter(conquestAfter(enemy, -lead, etaSecs), -lead - leadGain, rest),
    ) - netStars(conquestAfter(own, lead, remaining), conquestAfter(enemy, -lead, remaining)) : undefined;
    if (starSwing === 0 && remaining <= 120) return [];
    return [{
      ...center(o), id: `capture-${o.uid}`, kind: "capture_priority", objectiveUid: o.uid,
      label: "★ 优先抢占",
      tag: starSwing === 1 ? "+1星" : owner === "enemy" ? "断路" : "近翼",
      etaSecs, starSwing,
      priority: 90 + (starSwing ?? 0) * 20 + leadGain * 2 - etaSecs / remaining,
    }];
  });
}

export function buildDynamicHotspots(input: DynamicHotspotInput): DynamicHotspot[] {
  if (!input.brief.objectives.length) return [];
  const { phase, phaseRemainingSecs } = input;
  const remaining = phaseRemainingSecs == null || !Number.isFinite(phaseRemainingSecs)
    ? 0 : Math.min(900, Math.max(0, Math.floor(phaseRemainingSecs)));
  const early = phase === 1;
  const late = phase === 3 || (remaining > 0 && remaining <= 120);
  const candidates = [...captureHotspots(input, remaining), ...ownHotspots(input), ...enemyHotspots(input, early && !late)]
    .sort((a, b) => b.priority - a.priority || a.id.localeCompare(b.id));
  const limit: Record<DynamicHotspotKind, number> = {
    capture_priority: 2, own_recon: early && !late ? 3 : 2, own_aa: late ? 3 : 2,
    enemy_recon: late ? 1 : 2, enemy_aa: early && !late ? 1 : 2,
  };
  const selected: DynamicHotspot[] = [];
  const ids = new Set<string>();
  for (const candidate of candidates) {
    if (ids.has(candidate.id) || selected.filter(h => h.kind === candidate.kind).length >= limit[candidate.kind]) continue;
    if (selected.some(h => distance(h, candidate) < 160 ||
      (h.kind === candidate.kind && h.objectiveUid === candidate.objectiveUid && h.kind.startsWith("enemy_")))) continue;
    selected.push(candidate);
    ids.add(candidate.id);
  }
  return selected;
}
