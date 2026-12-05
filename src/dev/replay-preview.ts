import { activeKills } from "../replay/kill-feed";
// 回放视觉预览（dev/replay.html）：用虚构对局检查主题、单位模型、轨迹与战斗反馈，以及大量单位时的开销；
// “实际对局”场景读取 .local 里导出的一场真实对局（replay-match.ts），检查林地、驻守、搭载和射弹的表现。
// 只在开发服务器里使用，不进发布包。渲染器本身在 src/replay，以后由主窗口包成组件使用。

import "./replay-preview.css";

import { Color, Vector3 } from "three";

import {
  appendTrail,
  assignPlayerStyles,
  briefingTheme,
  EffectLayer,
  clock,
  findMap,
  FLASH_SECONDS,
  heightfieldTerrain,
  loadMapIndex,
  loadReplayMap,
  MatchPlayback,
  matchZones,
  modelSpecs,
  ObjectiveLayer,
  ProjectileLayer,
  projectileModelKinds,
  projectileStyle,
  PULSE_SECONDS,
  ReplayStage,
  replayThemes,
  setPlayIcon,
  sampleTrack,
  TrailLayer,
  unitModel,
  UnitLayer,
  type MapEntry,
  type ModelKind,
  type PlayerStyle,
  type ProjectileKind,
  type ReplayMap,
  type ReplayTerrain,
  type ReplayTheme,
  type ZoneOwner,
  type ZoneShape,
} from "../replay";
import { loadMatch, loadMatchIndex, type MatchEntry } from "./replay-match";
import {
  demoBuildings,
  demoCaptures,
  demoMissiles,
  demoPlayers,
  demoUnits,
  demoZones,
  heightAt,
  lapOf,
  LINEUP,
  lineupKinds,
  lineupSlot,
  lineupUnits,
  LOOP_SECONDS,
  MAP,
  mapTexture,
  SELF_ID,
  stressUnits,
  unitAt,
  type DemoUnit,
} from "./replay-scenario";
import { mountUnitGallery, type UnitGallery } from "./unit-gallery";

const el = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const params = new URLSearchParams(location.search);

type Scenario = "skirmish" | "lineup" | "stress" | "match";

let theme: ReplayTheme = replayThemes.find(t => t.id === params.get("theme")) ?? briefingTheme;
let styles = new Map<number, PlayerStyle>();
const colors = new Map<number, Color>();
const missileColor = new Color();

const stage = new ReplayStage(el("stage"), theme);
const ratio = stage.renderer.getPixelRatio();
const units = new UnitLayer(stage.scene, theme, ratio);
const trails = new TrailLayer(stage.scene, 60000);
const projectiles = new ProjectileLayer(stage.scene, units.light, theme);
const effects = new EffectLayer(stage.scene, theme, ratio);
const zones = new ObjectiveLayer(stage.scene, theme);
let terrain: ReplayTerrain | null = null;
/** 当前载入的地图："demo" 或地图资源的目录名（airbase）。 */
let mapId = "";
/** 打包好的地图资源（tools/replay-maps/pack_maps.py → public/replay-maps）。 */
const MAPS = "/replay-maps/";
let mapIndex: MapEntry[] | null = null;
let realMap: ReplayMap | null = null;
/** 真实地图上的目标区（map.json）；虚构对局借用前五个。 */
let mapZones: ZoneShape[] = [];
/** 场景坐标到世界坐标的平移：在真实地图上把虚构对局放到地图中央；实际对局不平移。 */
const shift = { x: 0, z: 0 };

let scenario: Scenario = (params.get("scenario") as Scenario) ?? (params.has("match") ? "match" : "skirmish");
let list: DemoUnit[] = [];
let byId = new Map<number, DemoUnit>();
let zoneIds: number[] = [];
let t = Number(params.get("t") ?? (scenario === "match" ? 300 : 40));
let playing = !params.has("paused");
let speed = 1;
let lastTick = 0;
/** 换场景、载入地图或对局期间时钟不走：否则虚构对局的 90 秒循环会把实际对局的起始时间绕回去。 */
let loading = true;
const opts = { pads: true, trails: true, shots: true, bullets: true, cover: true, garrison: true };

/** 实际对局：目录、已载入的对局与观察者。 */
let matches: MatchEntry[] = [];
let match: MatchPlayback | null = null;
let observer = Number(params.get("observer") ?? 0);

const duration = () => scenario === "match" && match ? match.scene.duration : LOOP_SECONDS;
const isMatch = () => scenario === "match" && match !== null;

// ---------------------------------------------------------------- 主题与配色

function roster() {
  if (isMatch()) return { players: match!.scene.players, self: observer };
  return { players: demoPlayers, self: SELF_ID };
}
function playerName(id: number) {
  return roster().players.find(p => p.id === id)?.name ?? String(id);
}

function applyTheme(next: ReplayTheme) {
  theme = next;
  const r = roster();
  styles = assignPlayerStyles(theme, r.players, r.self);
  colors.clear();
  for (const [id, s] of styles) colors.set(id, new Color(s.color));
  missileColor.set(theme.projectile.missile);
  match?.setStyles(styles, theme, observer);
  stage.setTheme(theme);
  units.setTheme(theme);
  projectiles.setTheme(theme);
  effects.setTheme(theme);
  zones.setTheme(theme);
  terrain?.setTheme(theme);
  gallery?.setTheme(theme);
  document.documentElement.style.setProperty("--replay-bg", theme.background);
  buildLegend();
  buildPins();
  stage.invalidate();
}

const kindLabel = (kind: ProjectileKind) => (kind === "bullet" ? "枪弹" : unitModel(kind).spec.label);

function buildLegend() {
  const legend = el("legend");
  legend.replaceChildren();
  for (const role of ["self", "ally", "enemy"] as const) {
    const group = document.createElement("span");
    for (const [id, s] of styles) {
      if (s.role !== role) continue;
      const dot = document.createElement("i");
      dot.style.background = s.color;
      dot.title = playerName(id);
      group.append(dot);
    }
    group.append(role === "self" ? "本机" : role === "ally" ? "队友" : "对手");
    legend.append(group);
  }
  const shot = document.createElement("span");
  shot.className = "shot";
  for (const kind of (isMatch() ? projectileModelKinds : ["missile"]) as ProjectileKind[]) {
    const dot = document.createElement("i");
    dot.style.background = dot.style.color = theme.projectile[kind];
    dot.title = kindLabel(kind);
    shot.append(dot);
  }
  shot.append(isMatch() ? "导弹 / 航弹 / 间瞄 / 火箭 / 炮弹" : "射弹");
  legend.append(shot);
  const zone = document.createElement("span");
  zone.className = "zone";
  for (const owner of ["neutral", "alpha", "bravo"] as const) {
    const box = document.createElement("i");
    box.style.borderColor = theme.objective[owner];
    zone.append(box);
  }
  zone.append(isMatch() ? "目标区 中立 / 我方 / 对方" : "目标区 中立 / Alpha / Bravo");
  legend.append(zone);
}

// ---------------------------------------------------------------- 地图

async function loadMap(source: string) {
  el("status").textContent = "正在载入地图…";
  terrain?.root.removeFromParent();
  terrain?.dispose();
  terrain = null;
  mapId = "";
  try {
    realMap = null;
    if (source !== "demo") {
      mapIndex ??= await loadMapIndex(MAPS);
      const entry = mapIndex.find(m => m.slug === source);
      if (!entry) throw new Error("地图资源里没有这张图");
      realMap = await loadReplayMap(MAPS, entry, units.light, theme);
      terrain = realMap.terrain;
      mapZones = realMap.info.objectives.map(o => ({ id: o.uid, name: o.name, outline: o.outline }));
      el("mapName").textContent = entry.scene;
    } else {
      terrain = heightfieldTerrain(units.light, theme, { bounds: MAP, segments: 128, heightAt, map: mapTexture(), buildings: demoBuildings() });
      mapZones = demoZones;
      el("mapName").textContent = "河谷镇";
    }
    el("status").textContent = "";
  } catch (error) {
    el("status").textContent = `无法载入 ${source} 地图：${(error as Error).message}。改用程序地形。`;
    el<HTMLSelectElement>("map-source").value = "demo";
    return loadMap("demo");
  }
  mapId = source;
  stage.scene.add(terrain.root);
}

function placeScenario() {
  if (!terrain) return;
  const b = terrain.bounds;
  const real = mapId !== "demo";
  shift.x = real && !isMatch() ? (b.xmin + b.xmax) / 2 - 3000 : 0;
  shift.z = real && !isMatch() ? (b.zmin + b.zmax) / 2 - 3000 : 0;
  const shapes = isMatch()
    ? match!.scene.zones.map(z => ({ id: z.uid, name: z.name, outline: z.outline }))
    : mapZones;
  zones.build(shapes, terrain.height);
  zoneIds = shapes.map(s => s.id);
  buildZoneLabels();
  el("mapKicker").textContent = isMatch() ? `实际对局 #${match!.scene.match}` : "演示地图";
  if (isMatch()) el("mapName").textContent = match!.scene.mapName;
  const ground = realMap?.info.terrain ? "游戏导出 GLB" : "烘焙高度与底图";
  const source = terrain.buildings ? `${ground} · ${terrain.buildings} 栋建筑` : ground;
  el("mapNote").textContent = isMatch()
    ? `${source} · ${match!.scene.units.length} 个单位 · ${clock(match!.scene.duration)}`
    : real ? `${source} · 对局为虚构` : `程序生成 · 6 × 6 km · ${terrain.buildings} 栋建筑`;
  el("data-note").textContent = isMatch() ? "本机对局数据" : "虚构数据";
}

/** 虚构对局的目标区编号 1–5 依次映射到当前地图的前五个目标区。 */
function zoneOwner(id: number, time: number): ZoneOwner {
  const index = zoneIds.indexOf(id) + 1;
  let owner: ZoneOwner = "neutral";
  if (scenario !== "skirmish") return index === 1 ? "alpha" : index === 2 ? "bravo" : owner;
  for (const [at, zone, next] of demoCaptures) if (zone === index && at <= time) owner = next;
  return owner;
}

const toWorld = (p: Vector3) => {
  p.x += shift.x;
  p.z += shift.z;
  p.y += terrain!.height(p.x, p.z);
  return p;
};

// ---------------------------------------------------------------- 场景

async function openMatch() {
  matches = await loadMatchIndex();
  if (!matches.length) throw new Error("index.json 是空的");
  const select = el<HTMLSelectElement>("match");
  select.replaceChildren(...matches.map(m => new Option(`#${m.match} · ${m.mapName} · ${clock(m.duration)}`, String(m.match))));
  const wanted = Number(params.get("match"));
  const entry = matches.find(m => m.match === wanted) ?? matches[0];
  select.value = String(entry.match);
  return entry;
}

async function useMatch(entry: MatchEntry) {
  el("status").textContent = `正在读取对局 #${entry.match}…`;
  const scene = await loadMatch(entry);
  mapIndex ??= await loadMapIndex(MAPS);
  const slug = findMap(mapIndex, scene.map)?.slug;
  if (!slug) throw new Error(`没有 ${scene.map} 的地图资源`);
  if (mapId !== slug) await loadMap(slug);
  if (mapId !== slug) throw new Error(`${scene.map} 的地图资源载入失败`);
  if (!scene.zones.length) scene.zones = matchZones(realMap!.info, scene.control, scene.zoneCount);
  match = new MatchPlayback(scene, { units, trails, projectiles, effects, zones, terrain: terrain! });
  if (!scene.players.some(p => p.id === observer)) observer = scene.players[0]?.id ?? 0;
  const select = el<HTMLSelectElement>("observer");
  select.replaceChildren(...scene.players.map(p => new Option(`${p.team === "alpha" ? "Alpha" : "Bravo"} · ${p.name}`, String(p.id))));
  select.value = String(observer);
  el("status").textContent = "";
}

async function setScenario(next: Scenario) {
  loading = true;
  if (next === "match" && !match) {
    try {
      await useMatch(await openMatch());
    } catch (error) {
      el("status").textContent = `无法载入实际对局：${(error as Error).message}。先用 bax replay-scene 导出（见开发指南）。`;
      next = "skirmish";
    }
  }
  if (next !== "match") {
    const wanted = el<HTMLSelectElement>("map-source").value;
    if (mapId !== wanted) await loadMap(wanted);
    terrain?.sampleBuildings(-Infinity);
  } else {
    const slug = findMap(mapIndex ?? [], match!.scene.map)?.slug;
    if (slug && mapId !== slug) {
      const entry = matches.find(m => m.match === match!.scene.match);
      if (entry) await useMatch(entry);
    }
  }
  scenario = next;
  for (const b of document.querySelectorAll<HTMLButtonElement>("[data-scenario]")) b.setAttribute("aria-pressed", String(b.dataset.scenario === next));
  el("stress-row").hidden = next !== "stress";
  el("match-row").hidden = el("observer-row").hidden = next !== "match";
  el<HTMLSelectElement>("map-source").disabled = next === "match";
  for (const id of ["opt-bullets", "opt-cover", "opt-garrison"]) el(id).closest("label")!.hidden = next !== "match";
  if (next === "match") {
    list = [];
    byId = new Map();
    el<HTMLSelectElement>("map-source").value = mapId;
  } else if (next === "skirmish") list = demoUnits();
  else if (next === "lineup") list = lineupUnits(LINEUP.cx, LINEUP.cz, LINEUP.spacing);
  else list = stressUnits(Number(el<HTMLSelectElement>("stress-count").value));
  if (next !== "match") byId = new Map(list.map(u => [u.id, u]));
  units.selected = next === "skirmish" ? list.find(u => u.player === SELF_ID && u.kind === "tank")?.id ?? null : null;
  units.hovered = null;
  t = Math.min(t, duration());
  const seek = el<HTMLInputElement>("seek");
  seek.max = String(duration());
  el("end").textContent = `/ ${clock(duration())}`;
  placeScenario();
  applyTheme(theme);
  setView(next === "stress" ? "wide" : "local");
  updateCard();
  loading = false;
}

function setView(view: "local" | "wide" | "top") {
  for (const id of ["local", "wide", "top"]) el(`view-${id}`).setAttribute("aria-pressed", String(id === view));
  if (!terrain) return;
  stage.yaw = -0.36;
  stage.tilt = view === "top" ? Math.PI / 2 - 0.001 : view === "wide" ? 1.02 : 0.82;
  if (view === "wide") {
    stage.fit(terrain.bounds, terrain.height((terrain.bounds.xmin + terrain.bounds.xmax) / 2, (terrain.bounds.zmin + terrain.bounds.zmax) / 2));
    return;
  }
  if (isMatch()) {
    // 观察者此刻在场的单位的中心；没有时取地图中心
    let n = 0;
    const sum = new Vector3(), p = new Vector3();
    for (const u of match!.scene.units) {
      if (u.player !== observer || t < u.born || (u.death !== null && t >= u.death) || !sampleTrack(u.track, t, p)) continue;
      sum.add(p);
      n++;
    }
    const b = terrain.bounds;
    if (n) sum.divideScalar(n); else sum.set((b.xmin + b.xmax) / 2, 0, (b.zmin + b.zmax) / 2);
    sum.y = terrain.height(sum.x, sum.z);
    stage.focus.copy(sum);
    stage.span = 1800;
    stage.invalidate();
    return;
  }
  const at = scenario === "lineup" ? new Vector3(LINEUP.cx, 0, LINEUP.cz) : new Vector3(3000, 0, 3080);
  toWorld(at);
  stage.focus.copy(at);
  stage.span = scenario === "lineup" ? 820 : 1650;
  stage.invalidate();
}

// ---------------------------------------------------------------- 每帧

const pos = new Vector3(), tmp = new Vector3(), a = new Vector3(), b = new Vector3();
const yaw = { yaw: 0 };
let sampled: DemoUnit = null as unknown as DemoUnit;
let sampledLap = 0;
const sampleUnit = (time: number, out: Vector3) => {
  if (!unitAt(sampled, time, out)) return false;
  if (sampled.motion.type === "pass" && lapOf(sampled, time) !== sampledLap) return false;
  toWorld(out);
  return true;
};
let missileIndex = 0;
function missileAt(index: number, time: number, out: Vector3) {
  const m = demoMissiles[index];
  if (time < m.launch || time >= m.hit) return false;
  const from = byId.get(m.from)!, to = byId.get(m.to)!;
  if (!unitAt(from, m.launch, a) || !unitAt(to, m.hit - 1e-3, b)) return false;
  toWorld(a).y += 6;
  toWorld(b);
  const f = (time - m.launch) / (m.hit - m.launch);
  out.lerpVectors(a, b, f);
  out.y += Math.sin(Math.PI * f) * a.distanceTo(b) * 0.12;
  return true;
}
const sampleMissile = (time: number, out: Vector3) => missileAt(missileIndex, time, out);

let caption = "";

function draw() {
  if (!terrain) return;
  const wpp = stage.worldPerPixel;
  units.showPads = opts.pads;
  units.begin(wpp, performance.now() / 1000);
  trails.begin(stage.camera, theme.trail.corePx / theme.trail.glowPx);
  projectiles.begin(wpp);
  effects.begin(wpp);
  terrain.frame(wpp);
  if (isMatch()) {
    match!.draw(t, wpp, theme, opts);
    const row = activeKills(match!.scene, t, 1)[0];
    caption = row ? `${clock(row.at)}　${row.killer?.name ?? "未知单位"} 击毁 ${row.victim.name}` : "";
  }
  else drawDemo(wpp);
  units.end();
  trails.end();
  projectiles.end();
  effects.end();
}

function drawDemo(wpp: number) {
  for (const u of list) {
    if (u.died !== null && t >= u.died) {
      const age = t - u.died;
      if (age < PULSE_SECONDS && unitAt(u, u.died - 1e-3, pos)) effects.pulse(toWorld(pos), age);
      continue;
    }
    if (!unitAt(u, t, pos, yaw)) continue;
    toWorld(pos);
    const model = u.model ?? u.kind;
    const air = modelSpecs[model].airborne;
    const ground = air ? terrain!.height(pos.x, pos.z) : pos.y;
    const selected = u.id === units.selected;
    const color = colors.get(u.player)!;
    const size = units.add({ id: u.id, kind: model, position: pos, ground, yaw: yaw.yaw, color, scale: selected ? 1.25 : 1 });
    if (opts.trails && scenario !== "lineup") {
      sampled = u;
      sampledLap = lapOf(u, t);
      const width = theme.trail.glowPx * wpp * (selected ? 1.45 : 1);
      appendTrail(trails, sampleUnit, t, u.kind === "jet" ? theme.trail.jetSeconds : air ? theme.trail.airSeconds : theme.trail.groundSeconds, color, width, theme.trail.gain, stressful() ? 8 : 16, air ? 0 : 1.5 + 2 * wpp, size * theme.trail.head);
    }
    if (opts.shots && u.fire && t >= u.fire.from) {
      const age = (t - u.fire.from) % u.fire.every;
      if (age < FLASH_SECONDS) effects.flash(tmp.copy(pos), age);
    }
  }

  caption = "";
  if (scenario === "skirmish") {
    const style = projectileStyle.missile;
    for (let i = 0; i < demoMissiles.length; i++) {
      if (!opts.shots || !missileAt(i, t, pos)) continue;
      missileAt(i, Math.min(t + 0.02, demoMissiles[i].hit - 1e-3), tmp);
      projectiles.add("missile", pos, tmp.sub(pos));
      missileIndex = i;
      appendTrail(trails, sampleMissile, t, style.trailSeconds, missileColor, theme.trail.glowPx * style.width * wpp, style.gain, 10);
    }
    const recent = list.filter(u => u.died !== null && t >= u.died && t - u.died < 3.5).sort((x, y) => y.died! - x.died!)[0];
    if (recent) {
      const shooter = demoMissiles.find(m => m.to === recent.id && Math.abs(m.hit - recent.died!) < 0.6);
      const source = shooter ? byId.get(shooter.from) : null;
      caption = `${clock(recent.died!)}　${source ? `${source.name} 击毁 ${recent.name}` : `${recent.name} 被击毁`}`;
    }
  }
  for (const id of zoneIds) zones.setOwner(id, zoneOwner(id, t));
}

const stressful = () => scenario === "stress" && list.length > 1500;

stage.onFrame = now => {
  if (playing && lastTick && !loading) {
    t += (now - lastTick) / 1000 * speed;
    if (t >= duration()) {
      if (isMatch()) { t = duration(); setPlaying(false); } else t -= LOOP_SECONDS;
    }
  }
  lastTick = playing ? now : 0;
  draw();
  placeLabels();
  keepFlickering();
};

// 林地里的单位暂停时也在闪：静止时按约 15 fps 低频重绘，没有隐蔽单位就不重绘
let flickerTimer = 0;
function keepFlickering() {
  if (playing || flickerTimer || !units.flickering) return;
  flickerTimer = window.setTimeout(() => { flickerTimer = 0; stage.invalidate(); }, 66);
}
stage.afterFrame = updatePanel;

// ---------------------------------------------------------------- 标签与面板

const labelHost = el("labels");
const hover = document.createElement("div");
hover.className = "unit-label";
hover.hidden = true;
labelHost.append(hover);
let zoneTags: HTMLSpanElement[] = [];
let lineupTags: HTMLSpanElement[] = [];
let pointer: { x: number; y: number } | null = null;

/** 单位的名称、所属玩家与模型；虚构对局与实际对局共用。 */
function unitInfo(id: number): { name: string; player: number; kind: ModelKind } | null {
  if (isMatch()) {
    const u = match!.scene.byId.get(id);
    return u ? { name: u.name, player: u.player, kind: match!.modelKind.get(id)! } : null;
  }
  const u = byId.get(id);
  return u ? { name: u.name, player: u.player, kind: u.model ?? u.kind } : null;
}

function buildZoneLabels() {
  for (const tag of zoneTags) tag.remove();
  zoneTags = zones.entries().map(z => {
    const tag = document.createElement("span");
    tag.className = "zone-label";
    tag.textContent = z.name;
    labelHost.prepend(tag);
    return tag;
  });
}

/** 固定读数（地图名、机位、图例、字幕）占住的区域：地图标签落在这里时收起，不压在读数上。 */
function reservedRects() {
  const host = labelHost.getBoundingClientRect();
  return [".map-title", ".view-switch", ".legend", ".caption:not([hidden])"].flatMap(sel => {
    const node = document.querySelector(sel);
    if (!node) return [];
    const r = node.getBoundingClientRect();
    return [{ left: r.left - host.left - 6, right: r.right - host.left + 6, top: r.top - host.top - 6, bottom: r.bottom - host.top + 6 }];
  });
}

function placeLabels() {
  const screen = { x: 0, y: 0 };
  const reserved = reservedRects();
  zones.entries().forEach((z, i) => {
    const tag = zoneTags[i];
    const p = stage.toScreen(z.anchor, screen);
    const w = tag.offsetWidth / 2 + 2, h = 8;
    tag.hidden = !p || reserved.some(r => p.x + w > r.left && p.x - w < r.right && p.y + h > r.top && p.y - h < r.bottom);
    if (tag.hidden || !p) return;
    tag.style.transform = `translate(${p.x.toFixed(1)}px, ${p.y.toFixed(1)}px) translate(-50%, -50%)`;
    tag.style.color = theme.objective[z.owner];
  });
  for (const tag of lineupTags) tag.remove();
  lineupTags = [];
  // 场景切换时地形异步载入，载入前不放标签
  if (scenario === "lineup" && terrain) {
    lineupKinds.forEach(({ model: kind }, index) => {
      const [x, z] = lineupSlot(index, 0, LINEUP.cx, LINEUP.cz, LINEUP.spacing, true);
      const p = toWorld(new Vector3(x, 0, z));
      const s = stage.toScreen(p);
      if (!s) return;
      const tag = document.createElement("span");
      tag.className = "lineup-label";
      tag.textContent = unitModel(kind).spec.label;
      tag.style.transform = `translate(${s.x.toFixed(1)}px, ${s.y.toFixed(1)}px) translate(-50%, 0)`;
      labelHost.append(tag);
      lineupTags.push(tag);
    });
  }
  hover.hidden = true;
  if (pointer && units.hovered !== null && units.hovered !== units.selected) {
    const u = unitInfo(units.hovered);
    if (u) {
      const owner = styles.get(u.player)!;
      const extra = isMatch() ? ` · ${match!.status(units.hovered, t)}` : "";
      hover.replaceChildren(Object.assign(document.createElement("b"), { textContent: u.name }), ` ${owner.label} · ${playerName(u.player)}${extra}`);
      hover.style.setProperty("--tag", owner.color);
      hover.hidden = false;
      const x = Math.min(pointer.x + 14, stage.width - hover.offsetWidth - 4);
      const y = Math.max(4, pointer.y - hover.offsetHeight - 12);
      hover.style.transform = `translate(${x}px, ${y}px)`;
    }
  }
  const cap = el("caption");
  cap.hidden = !caption;
  cap.textContent = caption;
}

let lastStats = 0;
function updatePanel() {
  el("clock").textContent = clock(t);
  const seek = el<HTMLInputElement>("seek");
  if (document.activeElement !== seek) seek.value = String(t);
  seek.style.setProperty("--pct", `${t / duration() * 100}%`);
  setPlayIcon(el("play"), playing);
  el("play").setAttribute("aria-label", playing ? "暂停" : "播放");
  el("speed").textContent = `${speed}×`;
  if (units.selected !== null) {
    if (isMatch()) el("unit-life").textContent = match!.status(units.selected, t);
    else {
      const u = byId.get(units.selected);
      el("unit-life").textContent = !u ? "" : u.died !== null && t >= u.died ? "已被击毁" : "在场";
    }
  }
  const now = performance.now();
  if (now - lastStats < 250) return;
  lastStats = now;
  const info = stage.info, fx = effects.stats, shots = projectiles.stats;
  const rows: [string, string][] = [["在场单位", String(units.stats.units)]];
  if (isMatch()) {
    const s = match!.stats;
    rows.push(["驻守 / 乘车 / 林地", `${s.garrisoned} / ${s.carried} / ${s.covered}`], ["残骸", String(s.wrecks)]);
    rows.push(
      ["导弹 / 航弹 / 间瞄", `${shots.missile} / ${shots.bomb} / ${shots.indirect}`],
      ["火箭 / 炮弹 / 枪弹", `${shots.rocket} / ${shots.shell} / ${shots.bullet}`],
    );
  } else {
    rows.push(["射弹", String(shots.missile)]);
  }
  rows.push(
    ["闪光 / 落点 / 预警 / 扩散圈", `${fx.flashes} / ${fx.impacts} / ${fx.marks} / ${fx.pulses}`],
    ["绘制次数", String(info.calls)],
    ["三角面", info.triangles.toLocaleString("zh-CN")],
    ["轨迹段", trails.segments.toLocaleString("zh-CN")],
    ["单帧 CPU", `${stage.cpuMs.toFixed(1)} ms`],
    ["帧率", playing && stage.frameInterval ? `${Math.round(1000 / stage.frameInterval)} fps` : "静止时不重绘"],
  );
  el("stats").replaceChildren(...rows.flatMap(([k, v]) => [Object.assign(document.createElement("dt"), { textContent: k }), Object.assign(document.createElement("dd"), { textContent: v })]));
  el("stats-note").hidden = !isMatch();
}

function updateCard() {
  const id = units.selected;
  const u = id !== null ? unitInfo(id) : null;
  el("unit-empty").hidden = !!u;
  el("unit-body").hidden = !u;
  if (!u) return;
  const owner = styles.get(u.player)!;
  el("unit-name").textContent = u.name;
  el("unit-owner").textContent = `${owner.label} · ${playerName(u.player)}`;
  el("unit-owner").style.color = owner.color;
  el("unit-kind").textContent = unitModel(u.kind).spec.label;
  el("unit-id").textContent = String(id);
}

function pin(at: number, color: string, title: string, className = "") {
  const node = document.createElement("i");
  node.className = className;
  node.style.left = `${at / duration() * 100}%`;
  node.style.background = color;
  node.title = title;
  return node;
}

function buildPins() {
  const pins = el("pins");
  pins.replaceChildren();
  if (isMatch()) {
    const scene = match!.scene;
    // 每次击毁一根细线，颜色为被击毁单位的玩家色；线密的地方就是交火最激烈的时段
    for (const [at, , victim] of scene.deaths) {
      const u = scene.byId.get(victim);
      if (u) pins.append(pin(at, styles.get(u.player)?.color ?? theme.players.neutral, `${clock(at)} ${u.name}`, "death"));
    }
    for (const c of scene.control) pins.append(pin(c.t, theme.objective[match!.zoneOwner(c.zone, c.t)], `${clock(c.t)} 目标区易手`, "capture"));
    return;
  }
  if (scenario !== "skirmish") return;
  for (const u of list) if (u.died !== null) pins.append(pin(u.died, styles.get(u.player)!.color, `${clock(u.died)} ${u.name}`));
  for (const [at, , owner] of demoCaptures) if (at > 0) pins.append(pin(at, theme.objective[owner], "", "capture"));
}

// ---------------------------------------------------------------- 控件

function setPlaying(on: boolean) {
  playing = on;
  lastTick = 0;
  stage.setAnimating(on);
  stage.invalidate();
}
function seekTo(s: number) {
  t = isMatch() ? Math.min(Math.max(s, 0), duration()) : ((s % LOOP_SECONDS) + LOOP_SECONDS) % LOOP_SECONDS;
  stage.invalidate();
}

stage.attachControls({
  onHover(x, y) {
    pointer = { x, y };
    const id = units.pick(stage.camera, x, y, stage.width, stage.height);
    if (id !== units.hovered) { units.hovered = id; stage.invalidate(); }
    else placeLabels();
  },
  onLeave() { pointer = null; if (units.hovered !== null) { units.hovered = null; stage.invalidate(); } },
  onClick(x, y) {
    units.selected = units.pick(stage.camera, x, y, stage.width, stage.height);
    updateCard();
    stage.invalidate();
  },
});

el("play").onclick = () => {
  if (!playing && isMatch() && t >= duration()) t = 0;
  setPlaying(!playing);
};
el("speed").onclick = () => {
  const rates = isMatch() ? [0.5, 1, 2, 4, 8, 16, 32] : [0.5, 1, 2, 4, 8];
  speed = rates[(rates.indexOf(speed) + 1) % rates.length];
  updatePanel();
};
el<HTMLInputElement>("seek").oninput = e => seekTo(Number((e.target as HTMLInputElement).value));
for (const v of ["local", "wide", "top"] as const) el(`view-${v}`).onclick = () => setView(v);
for (const button of document.querySelectorAll<HTMLButtonElement>("[data-scenario]")) button.onclick = () => void setScenario(button.dataset.scenario as Scenario);
el<HTMLSelectElement>("stress-count").onchange = () => void setScenario("stress");
el<HTMLSelectElement>("map-source").onchange = () => void setScenario(scenario);
el<HTMLSelectElement>("match").onchange = async e => {
  const entry = matches.find(m => String(m.match) === (e.target as HTMLSelectElement).value);
  if (!entry) return;
  match = null;
  try { await useMatch(entry); } catch (error) { el("status").textContent = `无法载入对局：${(error as Error).message}`; }
  void setScenario(match ? "match" : "skirmish");
};
el<HTMLSelectElement>("observer").onchange = e => {
  observer = Number((e.target as HTMLSelectElement).value);
  applyTheme(theme);
  updateCard();
};
for (const key of Object.keys(opts) as (keyof typeof opts)[]) {
  const box = el<HTMLInputElement>(`opt-${key}`);
  box.checked = opts[key];
  box.onchange = () => { opts[key] = box.checked; stage.invalidate(); };
}
const themeSelect = el<HTMLSelectElement>("theme");
for (const th of replayThemes) themeSelect.append(new Option(th.label, th.id, false, th.id === theme.id));
themeSelect.onchange = () => applyTheme(replayThemes.find(th => th.id === themeSelect.value)!);
window.addEventListener("keydown", e => {
  // 图鉴打开时方向键与翻页键滚动卡片，不控制回放；Esc 回到地图场景
  if (document.body.classList.contains("gallery")) {
    if (e.key === "Escape") { setTab(false); el("tab-scene").focus(); }
    return;
  }
  if ((e.target as HTMLElement).closest("input,select,button")) return;
  if (e.code === "Space") { e.preventDefault(); setPlaying(!playing); }
  const step = isMatch() ? 5 : 1;
  if (e.key === "ArrowLeft" || e.key === "ArrowRight") { e.preventDefault(); seekTo(t + (e.key === "ArrowRight" ? step : -step)); }
});

// ---------------------------------------------------------------- 模型图鉴

let gallery: UnitGallery | null = null;

function setTab(models: boolean) {
  el("tab-scene").setAttribute("aria-selected", String(!models));
  el("tab-models").setAttribute("aria-selected", String(models));
  el("scene-view").hidden = models;
  document.querySelector<HTMLElement>(".panel")!.hidden = models;
  el("transport").hidden = models;
  document.body.classList.toggle("gallery", models);
  if (models) gallery ??= mountUnitGallery(document.querySelector("main")!, theme, () => { setTab(false); el("tab-scene").focus(); });
  gallery?.show(models);
  if (!models) { stage.resize(); setPlaying(playing); }
  else stage.setAnimating(false);
  const url = new URL(location.href);
  if (models) url.searchParams.set("tab", "models"); else url.searchParams.delete("tab");
  history.replaceState(null, "", url);
}
el("tab-scene").onclick = () => setTab(false);
el("tab-models").onclick = () => setTab(true);

// ---------------------------------------------------------------- 启动

applyTheme(theme);
void (async () => {
  const select = el<HTMLSelectElement>("map-source");
  try {
    mapIndex = await loadMapIndex(MAPS);
    select.append(...mapIndex.map(m => new Option(`${m.scene}${m.terrain ? "（三维建筑）" : ""}`, m.slug)));
  } catch {
    // 没有打包的地图资源时只有程序地形
  }
  select.value = params.get("map") ?? "demo";
  if (!select.value) select.value = "demo";
  await setScenario(scenario);
  setPlaying(playing);
  if (params.get("tab") === "models") setTab(true);
})();
Object.assign(window, {
  baxReplayPreview: {
    get time() { return t; },
    seek: seekTo,
    setPlaying,
    setView,
    stage,
    units,
    trails,
    get match() { return match; },
    get terrain() { return terrain; },
  },
});
