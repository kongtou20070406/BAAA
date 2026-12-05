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
const { buildBattlefieldImpulse, buildWarmCurve, computeAcousticSend, CUE_PROFILES } = await vite.ssrLoadModule('/src/replay/sound-dsp.ts');
const { layoutZoneTags } = await vite.ssrLoadModule('/src/replay/label-layout.ts');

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

test('17-cue CC0/PD sound DSP profiles and zone tag docking work cleanly', () => {
  assert.equal(Object.keys(CUE_PROFILES).length, 17);
  const curve = buildWarmCurve(1.25);
  assert.ok(curve.length >= 256 && Math.abs(curve[curve.length - 1]) <= 1.001);
  const ir = buildBattlefieldImpulse(44100, 0.5);
  assert.equal(ir.left.length, ir.right.length);
  const near = computeAcousticSend('destroy', 100);
  const far = computeAcousticSend('destroy', 1500);
  assert.ok(far.delaySec > near.delaySec);
  const placed = layoutZoneTags(
    [{ id: 0, x: 400, y: 300, w: 60, h: 20 }, { id: 1, x: 405, y: 302, w: 60, h: 20 }],
    { width: 800, height: 600, reserved: [] },
  );
  assert.equal(placed.size, 2);
});
