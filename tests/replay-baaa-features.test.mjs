import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import test, { after } from 'node:test';
import { createServer } from 'vite';

const vite = await createServer({ configFile: false, server: { middlewareMode: true, hmr: false }, appType: 'custom' });
after(() => vite.close());

const { FOW_CONFIG, metersFromWorldUnits, unitSpecById, unitSpecsTable, worldUnitsFromMeters } = await vite.ssrLoadModule('/src/replay/unit-specs.ts');
const { estimateTeamVisibility, forestOpticalIntegral, hasLineOfSight } = await vite.ssrLoadModule('/src/replay/visibility.ts');
const { prepareScene } = await vite.ssrLoadModule('/src/replay/scene.ts');
const { computeReliefTransform } = await vite.ssrLoadModule('/src/replay/terrain.ts');
const { briefingTheme, replayThemes, satelliteTheme, thermalTheme } = await vite.ssrLoadModule('/src/replay/theme.ts');
const { unitModel, unitModelKinds } = await vite.ssrLoadModule('/src/replay/models.ts');
const { NUCLEAR_SECONDS } = await vite.ssrLoadModule('/src/replay/effects.ts');
const { audioSpeedThrottle, buildBattlefieldImpulse, buildWarmCurve, computeAcousticSend, CUE_PROFILES } = await vite.ssrLoadModule('/src/replay/sound-dsp.ts');
const { movementCue } = await vite.ssrLoadModule('/src/replay/sound-space.ts');
const { isNuclearMissileDetonation, soundEvents } = await vite.ssrLoadModule('/src/replay/sound-events.ts');
const { layoutBadgeGroups, layoutZoneTags } = await vite.ssrLoadModule('/src/replay/label-layout.ts');
const { VisionOverlay } = await vite.ssrLoadModule('/src/replay/vision-overlay.ts');
const { ProjectileLayer } = await vite.ssrLoadModule('/src/replay/projectiles.ts');
const { lightUniforms } = await vite.ssrLoadModule('/src/replay/materials.ts');
const { Scene } = await vite.ssrLoadModule('three');

test('src/replay enforces ADR-0019 import isolation and ADR-0002 zero anti-cheat / camera spying', async () => {
  const dir = new URL('../src/replay/', import.meta.url);
  const entries = await readdir(dir, { withFileTypes: true });
  const allowedExternal = [
    /^three(\/.*)?$/,
    /^mediabunny$/,
    /^\.\//,
    /^\.\.\/replay-soundbank\//,
    /^\.\.\/shared\/bindings\/UnitClass$/,
  ];
  for (const e of entries) {
    if (!e.isFile() || !e.name.endsWith('.ts')) continue;
    const src = await readFile(new URL(e.name, dir), 'utf8');
    assert.equal(/VisionAnomaly|detectVisionAnomalies|PlayerCamera|setTrackedCamera/.test(src), false, `${e.name} must not contain anti-cheat or camera-tracking logic`);
    for (const m of src.matchAll(/\bfrom\s+["']([^"']+)["']/g)) {
      const spec = m[1];
      assert.ok(allowedExternal.some(rx => rx.test(spec)), `${e.name} has forbidden import: ${spec}`);
    }
  }
});

test('1.3.0 unit-specs catalog loads 547 units and 25 air-defense radar platforms', () => {
  assert.equal(unitSpecsTable.size, 547);
  const radars = [...unitSpecsTable.values()].filter(u => u.isAirDefenseRadar);
  assert.equal(radars.length, 25);
  assert.equal(FOW_CONFIG.worldToDisplayScale, 2);
  assert.equal(worldUnitsFromMeters(4000), 2000);
  assert.equal(metersFromWorldUnits(2000), 4000);
  const pantsir = unitSpecById(12);
  assert.ok(pantsir && pantsir.isAirDefenseRadar);
  assert.equal(pantsir.radarLowAlt, 4000);
  assert.equal(pantsir.radarHighAlt, 4000);
  const heavySam = unitSpecById(156);
  assert.ok(heavySam && heavySam.isAirDefenseRadar);
  assert.equal(heavySam.radarHighAlt, 8000);
});

test('strict 1.0x native elevation transform never exaggerates terrain height', () => {
  const samples = new Float32Array([98, 98, 100, 112, 130, 148, 165, 190]);
  const relief = computeReliefTransform(samples);
  assert.equal(relief.scale, 1);
  for (const y of samples) assert.equal(relief.mapY(y), y);
});

test('Briefing signature themes (briefing, satellite) and thermal skin theme are all defined and decoupled', () => {
  const ids = replayThemes.map(t => t.id);
  assert.deepEqual(ids, ['briefing', 'satellite', 'thermal']);
  assert.equal(briefingTheme.id, 'briefing');
  assert.equal(satelliteTheme.id, 'satellite');
  assert.equal(thermalTheme.id, 'thermal');
  assert.ok((satelliteTheme.terrain.colorMix ?? 0) > 0.5);
  assert.equal(briefingTheme.style?.realism, 0);
  assert.equal(briefingTheme.style?.buildingDetail, 0);
  assert.equal(satelliteTheme.style?.realism, 1);
  assert.equal(satelliteTheme.style?.buildingDetail, 1);
  assert.ok((satelliteTheme.style?.reliefGain ?? 0) > (briefingTheme.style?.reliefGain ?? 0));
  assert.ok((briefingTheme.style?.gridAlpha ?? 0) > (satelliteTheme.style?.gridAlpha ?? 0));
  // 统一太阳方位角：X<0, Z>0 对齐 terrain.ts 的 (-0.62, 0.66) 烘焙阴影方向
  for (const t of [briefingTheme, satelliteTheme, thermalTheme]) {
    assert.ok(t.light.dir[0] < 0 && t.light.dir[1] > 0 && t.light.dir[2] > 0, `${t.id} sun azimuth`);
  }
});

test('34 normalized low-poly briefing unit models all build cleanly with positive scale', () => {
  assert.equal(unitModelKinds.length, 34);
  for (const kind of unitModelKinds) {
    const m = unitModel(kind);
    assert.ok(m.geometry.getAttribute('position').count > 0, kind);
    assert.ok(m.spec.minWorld > 0 && m.spec.screenPx > 0, kind);
  }
  for (const kind of ['tiltrotor', 'stealthJet', 'flyingWing']) {
    assert.ok(unitModelKinds.includes(kind), `missing model ${kind}`);
  }
  assert.ok(NUCLEAR_SECONDS >= 5);
});

test('pure 3D LOS visibility respects occluders, forest integral, and live radar ON/OFF state', () => {
  const flatTerrain = { height: () => 100, occluderHeight: () => 100, forestAt: () => 0 };
  const wallTerrain = {
    height: () => 100,
    occluderHeight: (x) => (x > 230 && x < 270 ? 140 : 100),
    forestAt: () => 0,
  };
  assert.equal(hasLineOfSight(flatTerrain, 0, 103, 0, 500, 103, 0, false), true);
  assert.equal(hasLineOfSight(wallTerrain, 0, 103, 0, 500, 103, 0, false), false);
  assert.ok(forestOpticalIntegral(40) > 40);

  // 高空目标位于 3000 wu（6000 UI m）：重型防空 #156 被动高空光学 4000m(2000wu) 看不到，开启雷达 8000m(4000wu) 后点亮
  const scene = prepareScene({
    format: 1,
    match: 9001,
    map: null,
    mapName: 'Test',
    duration: 60,
    winner: null,
    hasRadarTelemetry: true,
    players: [
      { id: 1, name: 'A', team: 'alpha' },
      { id: 2, name: 'B', team: 'bravo' },
    ],
    units: [
      {
        id: 10, player: 1, unit: 156, kind: 'airDefense', name: 'S-300',
        born: 0, end: null, death: null, track: [0, 0, 100, 0, 60, 0, 100, 0],
        radar: [20, 1, 40, 0],
      },
      {
        id: 20, player: 2, unit: 283, kind: 'jet', type: 16, name: 'F-15EX',
        born: 0, end: null, death: null, track: [0, 3000, 520, 0, 60, 3000, 520, 0],
      },
    ],
    missiles: [], shots: [], ammo: {}, deaths: [], control: [],
  });
  assert.equal(estimateTeamVisibility(scene, flatTerrain, 'alpha', 10).get(20)?.state, 'hidden');
  assert.equal(estimateTeamVisibility(scene, flatTerrain, 'alpha', 25).get(20)?.state, 'spotted');
  assert.equal(estimateTeamVisibility(scene, flatTerrain, 'alpha', 45).get(20)?.state, 'hidden');
});

test('17-cue CC0/PD sound DSP profiles, master bus anti-clip order, speed throttle, and tracked fallback work cleanly', async () => {
  assert.equal(Object.keys(CUE_PROFILES).length, 17);
  const curve = buildWarmCurve(1.18);
  assert.ok(curve.length >= 256 && Math.abs(curve[curve.length - 1]) <= 1.001);
  const ir = buildBattlefieldImpulse(44100, 0.5);
  assert.equal(ir.left.length, ir.right.length);
  const near = computeAcousticSend('destroy', 100);
  const far = computeAcousticSend('destroy', 1500);
  assert.ok(far.delaySec > near.delaySec);
  // 校验母带链顺序：comp -> saturator -> limiter，避免 WaveShaper 硬削波先于压缩器
  const soundSrc = await readFile(new URL('../src/replay/sound.ts', import.meta.url), 'utf8');
  assert.match(soundSrc, /\.connect\(comp\)\.connect\(saturator\)\.connect\(limiter\)\.connect\(master\)/);
  // 校验倍速自适应衰减（8x/16x 衰减电平、拉长冷却并关闭低优先级轻武器与引擎循环）
  const t1 = audioSpeedThrottle(1);
  const t4 = audioSpeedThrottle(4);
  const t16 = audioSpeedThrottle(16);
  assert.equal(t1.playMovement, true);
  assert.equal(t1.suppressSmall, false);
  assert.ok(t4.gapScale > t1.gapScale && t16.gapScale > t4.gapScale);
  assert.ok(t16.maxPerTick < t1.maxPerTick && t16.gainScale < t4.gainScale);
  assert.equal(t16.playMovement, false);
  assert.equal(t16.suppressSmall, true);
  // 校验 1.3.0 履带/倾转旋翼兜底映射
  assert.equal(movementCue({ unit: 99999, model: 'tank' }), 'tracks');
  assert.equal(movementCue({ unit: 99999, model: 'artillery' }), 'tracks');
  assert.equal(movementCue({ unit: 99999, model: 'tiltrotor' }), 'rotor');
  assert.equal(movementCue({ unit: 99999, model: 'transport' }), null);
  const placed = layoutZoneTags(
    [{ id: 0, x: 400, y: 300, w: 60, h: 20 }, { id: 1, x: 405, y: 302, w: 60, h: 20 }],
    { width: 800, height: 600, reserved: [] },
  );
  assert.equal(placed.size, 2);
});

test('unified nuclear detonation predicate keeps VFX and SFX strictly synchronized', () => {
  const makeScene = (endY, deaths = []) => prepareScene({
    format: 1, match: 9002, map: null, mapName: 'NukeTest', duration: 60, winner: null,
    players: [{ id: 1, name: 'A', team: 'alpha' }, { id: 2, name: 'B', team: 'bravo' }],
    units: [
      { id: 10, player: 1, unit: 299, kind: 'jet', type: 16, name: 'B-2', born: 0, end: null, death: null, track: [0, 0, 500, 0, 60, 0, 500, 0] },
      { id: 20, player: 2, unit: 156, kind: 'airDefense', name: 'S-300', born: 0, end: null, death: null, track: [0, 1000, 100, 1000, 60, 1000, 100, 1000] },
    ],
    missiles: [{
      id: 100, player: 1, ammo: 304, source: 10, target: 20, born: 10, end: 20,
      track: [10, 0, 500, 0, 19.8, 1000, endY, 1000, 20, 1000, endY, 1000],
    }],
    shots: [],
    ammo: { '304': { name: 'B61 Nuclear', kind: 'missile', trajectory: 0, speed: 300, aoe: 300 } },
    deaths,
    control: [],
  });

  // 1) 空爆 35m AGL（< 45m）：视觉与音效均统一触发核爆（消除旧版 25–45m 音画分裂）
  const airburstScene = makeScene(135);
  const m1 = airburstScene.missiles[0];
  assert.equal(isNuclearMissileDetonation(airburstScene, m1, { x: 1000, y: 135, z: 1000 }, 100), true);
  const ev1 = soundEvents(airburstScene, () => true, () => 100);
  assert.ok(ev1.some(e => e.cue === 'nuclear'), '35m AGL nuclear airburst must trigger nuclear audio');

  // 2) 高空 220m AGL 被拦截（> 45m 且无阵亡）：视觉与音效均不误报核爆
  const interceptedScene = makeScene(320);
  const m2 = interceptedScene.missiles[0];
  assert.equal(isNuclearMissileDetonation(interceptedScene, m2, { x: 1000, y: 320, z: 1000 }, 100), false);
  const ev2 = soundEvents(interceptedScene, () => true, () => 100);
  assert.equal(ev2.some(e => e.cue === 'nuclear'), false, 'high-altitude intercepted nuke must not trigger nuclear audio');
});

test('stacked badge cycling retains selected unit in memberIds without ejecting', () => {
  const candidates = [30, 10, 20].map(id => ({
    id,
    item: { id, selected: id === 20 },
    stackKey: 'alpha:own:156',
    stackRadius: 50,
    groupKey: 'alpha:ground:own',
    groupRadius: 70,
    priority: id === 20 ? 3 : 1,
    tieBreaker: 100,
    anchorX: 300 + (id - 20) * 0.4,
    anchorY: 240,
    cellW: 44,
    cellH: 34,
    soloW: 80,
    soloH: 48,
  }));
  const groups = layoutBadgeGroups(candidates, { width: 1280, height: 720, reserved: [] });
  assert.equal(groups.length, 1);
  assert.equal(groups[0].cells.length, 1);
  const cell = groups[0].cells[0];
  assert.equal(cell.id, 20);
  assert.deepEqual(cell.memberIds, [10, 20, 30]);
});

test('VisionOverlay defers 384x384 grid rasterization when off and ProjectileLayer preserves shared model cache on dispose', () => {
  const scene = new Scene();
  const vision = new VisionOverlay(scene, briefingTheme);
  let heightCalls = 0;
  const fakeTerrain = {
    bounds: { xmin: 0, xmax: 1000, zmin: 0, zmax: 1000 },
    height: () => 0,
    rawHeight: () => { heightCalls++; return 0; },
    occluders: [],
    cover: null,
  };
  vision.setTerrain(fakeTerrain, 'test-lazy-map');
  assert.equal(vision.isSpecReady, false);
  assert.equal(heightCalls, 0);
  vision.setMode('both');
  assert.equal(vision.isSpecReady, true);
  assert.ok(heightCalls > 0);
  vision.dispose();

  // ProjectileLayer 销毁不得污染 models.ts 共享缓存几何
  const cachedMissileGeo = unitModel('missile').geometry;
  let sharedDisposed = false;
  cachedMissileGeo.addEventListener('dispose', () => { sharedDisposed = true; });
  const proj = new ProjectileLayer(scene, lightUniforms(briefingTheme), briefingTheme, 8);
  proj.dispose();
  assert.equal(sharedDisposed, false);
});
