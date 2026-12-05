import assert from 'node:assert/strict';
import test, { after } from 'node:test';
import { createServer } from 'vite';

const vite = await createServer({ configFile: false, server: { middlewareMode: true, hmr: false }, appType: 'custom' });
after(() => vite.close());
const { isRadarActiveAt, prepareScene, radarStatusAt } = await vite.ssrLoadModule('/src/replay/scene.ts');

const baseFile = {
  format: 1,
  match: 9000002,
  client: '1.3.0.1',
  map: null,
  mapName: 'Testland',
  duration: 120,
  winner: null,
  players: [],
  missiles: [],
  shots: [],
  ammo: {},
  deaths: [],
  control: [],
};

test('prepareScene preserves live radar tracks and derives hasRadarTelemetry', () => {
  const scene = prepareScene({
    ...baseFile,
    hasRadarTelemetry: true,
    units: [
      {
        id: 20, player: 11, unit: 12, kind: 'airDefense', name: 'Pantsir S1',
        born: 10, end: null, death: null, track: [10, 0, 0, 0],
        radar: [20.5, 1, 30.5, 0, 35.5, 1],
      },
      {
        id: 21, player: 11, unit: 31, kind: 'airDefense', name: 'Tor',
        born: 10, end: null, death: null, track: [10, 10, 0, 0],
      },
    ],
  });
  assert.equal(scene.hasRadarTelemetry, true);
  assert.deepEqual(scene.units[0].radar, [20.5, 1, 30.5, 0, 35.5, 1]);
  assert.equal(scene.units[1].radar, undefined);

  // 未显式写 hasRadarTelemetry 但存在单元 radar 轨迹时自动推导为 true
  const inferred = prepareScene({
    ...baseFile,
    units: [{
      id: 20, player: 11, unit: 12, kind: 'airDefense', name: 'Pantsir S1',
      born: 10, end: null, death: null, track: [10, 0, 0, 0],
      radar: [20.5, 1],
    }],
  });
  assert.equal(inferred.hasRadarTelemetry, true);

  // 旧场景既无标志也无轨迹时为 false
  const legacy = prepareScene({ ...baseFile, units: [] });
  assert.equal(legacy.hasRadarTelemetry, false);
});

test('radarStatusAt follows step transitions, spawns off, and falls back cleanly on legacy scenes', () => {
  const sam = { radar: [20.5, 1, 30.5, 0, 35.5, 1] };
  assert.equal(radarStatusAt(sam, true, 15, true), 'off');
  assert.equal(radarStatusAt(sam, true, 20.5, true), 'on');
  assert.equal(radarStatusAt(sam, true, 28, true), 'on');
  assert.equal(radarStatusAt(sam, true, 30.5, true), 'off');
  assert.equal(radarStatusAt(sam, true, 35.5, true), 'on');
  assert.equal(isRadarActiveAt(sam, true, 20.5, true), true);
  assert.equal(isRadarActiveAt(sam, true, 30.5, true), false);

  // 含遥测但全程未开机的防空单位严格判定为关闭；无雷达硬件单位为 none
  assert.equal(radarStatusAt({}, true, 50, true), 'off');
  assert.equal(radarStatusAt({}, false, 50, true), 'none');

  // 旧版静态场景无遥测时按 assumeWhenMissing 回退
  assert.equal(radarStatusAt({}, true, 50, false, true), 'assumed_on');
  assert.equal(isRadarActiveAt({}, true, 50, false, true), true);
  assert.equal(radarStatusAt({}, true, 50, false, false), 'off');
  assert.equal(isRadarActiveAt({}, true, 50, false, false), false);
});
