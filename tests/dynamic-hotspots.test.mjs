import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test, { after } from 'node:test';
import { createServer } from 'vite';

const vite = await createServer({
  configFile: false,
  optimizeDeps: { noDiscovery: true },
  server: { middlewareMode: true, hmr: false, ws: false },
  appType: 'custom',
});
after(() => vite.close());
const { buildDynamicHotspots, objectiveOwnership } = await vite.ssrLoadModule('/src/shared/dynamic-hotspots.ts');
const { TERRAIN_CLASS, buildMapBrief, inferLiveMapLayout, loadMapBrief } =
  await vite.ssrLoadModule('/src/shared/map-brief.ts');

const objective = (uid, cx, cz) => ({ uid, name: `Zone ${uid}`, cx, cz, radiusM: 40, outlineNorm: [] });
const prior = (id, kind, objectiveUid, x, z, coverTag) =>
  ({ id, kind, objectiveUid, x, z, coverTag, priorScore: 1 });

function fixture() {
  return {
    bounds: { xmin: 0, xmax: 4000, zmin: 0, zmax: 4000 },
    objectives: [
      objective(11, 1450, 2000), objective(7, 1850, 2000), objective(13, 2400, 2000),
      objective(25, 1850, 2700), objective(33, 1650, 3100),
    ],
    sideSpawns: { alpha: [300, 2000], bravo: [3700, 2000] },
    miniMap: { cols: 40, rows: 40, cover: Array(1600).fill(TERRAIN_CLASS.open), elevNorm: Array(1600).fill(0.5) },
    priorsBySide: {
      alpha: [
        prior('alpha-r', 'recon', 11, 1200, 1850, '近林'),
        prior('alpha-duplicate', 'sam_supply', 11, 1205, 1855, '贴路'),
        prior('alpha-aa', 'sam_supply', 11, 950, 2250, '贴路'),
        prior('alpha-forward', 'recon', 13, 2200, 2200, '高于点位'),
      ],
      bravo: [prior('bravo-r', 'recon', 13, 2600, 1800, '高于点位')],
    },
    anchors: [],
  };
}

const owners = { 11: 'ally', 7: 'neutral', 13: 'enemy', 25: 'neutral', 33: 'neutral' };
function hotspots(brief, extra = {}) {
  return buildDynamicHotspots({
    brief, phase: 1, phaseRemainingSecs: null, perspectiveSide: 'alpha', enemySide: 'bravo',
    objectiveStates: owners, ...extra,
  });
}

test('maps only explicit UID evidence, including sparse data and flipped view', () => {
  const brief = fixture();
  assert.deepEqual(objectiveOwnership(brief, { objectiveStates: ['ally', 'ally', 'enemy', 'neutral', 'neutral'] }), {});
  assert.deepEqual(objectiveOwnership(brief, { objectiveStates: { 11: 'ally', 7: 'neutral', 99: 'enemy' } }, true),
    { 11: 'enemy', 7: 'neutral' });
  assert.deepEqual(objectiveOwnership(brief, { objectiveStates: [{ uid: 13, state: 'enemy' }] }), { 13: 'enemy' });
  assert.deepEqual(objectiveOwnership(brief, { objectiveStates: [{ uid: 13, state: 'enemy' }, { uid: 13, state: 'ally' }] }), {});
});

test('own phase suggestions follow perspective priors, ownership and spacing', () => {
  const brief = fixture();
  const opening = hotspots(brief);
  assert.equal(opening.find(h => h.kind === 'own_recon').label, '侦察 · 林缘');
  assert.equal(opening.find(h => h.kind === 'own_aa').label, '防空伞 · 贴路');
  assert.ok(!opening.some(h => h.id.endsWith('alpha-forward') || h.id.endsWith('alpha-duplicate')));
  const late = hotspots(brief, { phase: 3 });
  assert.equal(late[0].kind, 'own_aa');
  const flipped = objectiveOwnership(brief, { objectiveStates: owners }, true);
  const bravo = hotspots(brief, { perspectiveSide: 'bravo', enemySide: 'alpha', objectiveStates: flipped });
  assert.equal(bravo.find(h => h.kind === 'own_recon').label, '侦察 · 高地');
  assert.ok(!bravo.some(h => h.id.includes('alpha-r')));
  assert.equal(bravo.find(h => h.kind === 'enemy_recon').objectiveUid, 11);
  assert.deepEqual(hotspots(brief), opening);
  for (const [i, h] of opening.entries()) {
    for (const other of opening.slice(i + 1)) assert.ok(Math.hypot(h.x - other.x, h.z - other.z) >= 160);
  }
});

test('enemy estimates use correct distance bands, frontline recon, rear AA and safe terrain', () => {
  const brief = fixture();
  const center = brief.objectives.find(o => o.uid === 13);
  const check = (phase, kind, label, min, max, side) => {
    const pin = hotspots(brief, { phase }).find(h => h.kind === kind);
    assert.equal(pin.objectiveUid, center.uid);
    assert.equal(pin.label, label);
    const d = Math.hypot(pin.x - center.cx, pin.z - center.cz);
    assert.ok(d >= min && d <= max && (pin.x - center.cx) * side > 0);
    assert.equal(pin.tag, undefined);
    return pin;
  };
  const recon = check(1, 'enemy_recon', '敌眼位?', 180, 420, -1);
  check(3, 'enemy_aa', '敌防空?', 450, 800, 1);
  brief.miniMap.cover[Math.floor(recon.z / 100) * 40 + Math.floor(recon.x / 100)] = TERRAIN_CLASS.water;
  assert.notDeepEqual(check(1, 'enemy_recon', '敌眼位?', 180, 420, -1), recon);
  const edge = hotspots(brief, { objectiveStates: {} }).find(h => h.kind === 'enemy_recon');
  assert.equal(edge.objectiveUid, undefined);
  assert.ok(Math.hypot(4000 - edge.x, 2000 - edge.z) >= 180);
  assert.ok(Math.hypot(4000 - edge.x, 2000 - edge.z) <= 420);
  brief.miniMap.cover.fill(TERRAIN_CLASS.water);
  assert.deepEqual(hotspots(brief), []);
});

test('capture ranks reachable objectives by phase-end star swing and limits output to two', () => {
  const brief = fixture();
  const capture = (extra) => hotspots(brief, extra).filter(h => h.kind === 'capture_priority');
  const long = capture({ phaseRemainingSecs: 450, ownConquest: 0, enemyConquest: 0 });
  assert.equal(long.length, 2);
  assert.equal(long[0].objectiveUid, 13);
  assert.equal(long[0].starSwing, 2);
  assert.equal(long[0].label, '★ 优先抢占');
  assert.equal(long[0].tag, '断路');
  assert.equal(long[1].tag, '+1星');
  assert.deepEqual(capture({ phaseRemainingSecs: 20, ownConquest: 0, enemyConquest: 0 }), []);
  assert.deepEqual(capture({ phaseRemainingSecs: 50, ownConquest: 0, enemyConquest: 0 }), []);
  assert.equal(capture({ phaseRemainingSecs: 90, ownConquest: 190, enemyConquest: 0 })[0].tag, '+1星');
  const preview = capture({ phaseRemainingSecs: 50 });
  assert.equal(preview[0].tag, '近翼');
  assert.equal(preview[0].starSwing, undefined);
});

test('P1 opening, P2 forward screen and P3 tighter screen select different coordinates for both sides', () => {
  for (const side of ['alpha', 'bravo']) {
    const brief = fixture();
    const orient = x => side === 'alpha' ? x : 4000 - x;
    const otherSide = side === 'alpha' ? 'bravo' : 'alpha';
    brief.objectives = [objective(5, orient(500), 2000), objective(11, orient(1200), 2000), objective(7, orient(1980), 2000),
      objective(13, orient(2900), 2000)];
    brief.priorsBySide[side] = [
      ...[1760, 1590, 1380].map(x => prior(`eye-${x}`, 'recon', 11, orient(x), 2010, '近林')),
      ...[1460, 960, 700].map(x => prior(`aa-${x}`, 'sam_supply', 11, orient(x), 2000, '贴路')),
      { ...prior('deep-eye', 'recon', 5, orient(890), 2000, '近林'), priorScore: 4 },
    ];
    const rows = [1, 2, 3].map(phase => {
      const result = hotspots(brief, { phase, perspectiveSide: side, enemySide: otherSide,
        objectiveStates: { 5: 'ally', 11: 'ally', 7: 'neutral', 13: 'enemy' } });
      assert.ok(result.every(h => h.tag === undefined));
      if (phase !== 1) assert.ok(!result.some(h => h.id === 'dynamic-deep-eye'));
      return ['own_recon', 'own_aa'].map(kind => orient(result.find(h => h.kind === kind).x));
    });
    assert.deepEqual(rows, [[1760, 1460], [1590, 960], [1380, 700]], side);
  }
});

test('enemy priors and road/forest adjacency change legal enemy locations', () => {
  const brief = fixture();
  const pick = kind => hotspots(brief, { phase: 2 }).find(h => h.kind === kind);
  const fallback = pick('enemy_recon');
  brief.priorsBySide.bravo = [
    prior('bravo-forward', 'recon', 13, 2180, 1870, ''),
    prior('bravo-wrong-sector', 'recon', 13, 2700, 2000, ''),
  ];
  const fromPrior = pick('enemy_recon');
  assert.notEqual(fromPrior.id, fallback.id);
  assert.deepEqual([fromPrior.x, fromPrior.z], [2180, 1870]);
  const noRoad = pick('enemy_aa');
  brief.miniMap.cover[17 * 40 + 29] = TERRAIN_CLASS.road;
  brief.miniMap.cover[16 * 40 + 29] = TERRAIN_CLASS.forest;
  const withRoad = pick('enemy_aa');
  assert.notEqual(withRoad.id, noRoad.id);
  assert.ok(withRoad.z < 1900 && withRoad.x > 2400);
  brief.miniMap.cover.fill(TERRAIN_CLASS.open);
  brief.priorsBySide.bravo.push(prior('bravo-aa', 'sam_supply', 13, 2990, 1750, ''));
  const aaPrior = pick('enemy_aa');
  assert.deepEqual([aaPrior.x, aaPrior.z], [2990, 1750]);
});

test('partial identity suggests known targets without inventing neutral objectives or star counts', () => {
  const brief = fixture();
  const picks = extra => hotspots(brief, {
    phaseRemainingSecs: 450, objectiveStates: { 11: 'ally', 7: 'neutral', 13: 'enemy' },
    ownConquest: 0, enemyConquest: 0, ...extra,
  }).filter(h => h.kind === 'capture_priority');
  for (const options of [{}, { ownZones: 0, enemyZones: 1 }]) {
    const unscored = picks(options);
    assert.deepEqual(unscored.map(h => h.objectiveUid), [13, 7]);
    assert.ok(unscored.every(h => h.starSwing === undefined && h.tag !== '+1星'));
  }
  assert.deepEqual(picks({ ownZones: 1, enemyZones: 1 }).map(h => [h.objectiveUid, h.starSwing]), [[13, 2], [7, 1]]);
  assert.deepEqual(picks({ objectiveStates: {} }), []);
});

test('Airbase 1v1 and 5v5 use distinct cached briefs and only expose active objective UIDs', async t => {
  const info = JSON.parse(await readFile(new URL('../public/replay-maps/airbase/map.json', import.meta.url)));
  const roster = (alpha, bravo) => [
    ...Array.from({ length: alpha }, () => ({ team: 'alpha' })),
    ...Array.from({ length: bravo }, () => ({ team: 'bravo' })),
    { team: 'spectators' },
  ];
  const current = { phase: 'deployment', mode: 'custom', rosterKnown: true, players: roster(5, 5) };
  const one = inferLiveMapLayout({ current, replay: { players: roster(1, 1) } });
  const five = inferLiveMapLayout({ current, replay: null });
  assert.equal(one, '1v1');
  assert.equal(five, '5v5');
  assert.equal(inferLiveMapLayout({ current: { ...current, players: roster(2, 1) } }), '2v1');
  for (const overrides of [
    { mode: 'ranked' }, { rosterKnown: false }, { phase: 'ended' },
    { players: [...roster(1, 1), { team: null }] }, { players: roster(0, 1) }, { players: roster(6, 1) },
  ]) {
    assert.equal(inferLiveMapLayout({ current: { ...current, ...overrides } }), 'matchmaking');
  }

  t.mock.method(globalThis, 'fetch', async url =>
    String(url).endsWith('/map.json') ? Response.json(info) : new Response(null, { status: 404 }));
  const oneLoad = loadMapBrief('airbase', '/layout-test', one);
  const fiveLoad = loadMapBrief('airbase', '/layout-test', five);
  assert.equal(loadMapBrief('airbase', '/layout-test/', one), oneLoad);
  assert.notEqual(oneLoad, fiveLoad);
  const [small, large, offline] = await Promise.all([oneLoad, fiveLoad, loadMapBrief('airbase', '/layout-test')]);
  const uids = brief => new Set(brief.objectives.map(o => o.uid));
  assert.deepEqual(uids(small), new Set([31, 35, 36, 37, 50, 99]));
  assert.deepEqual(uids(large), new Set([31, 32, 33, 35, 36, 37, 50, 99, 119, 120]));
  assert.deepEqual(uids(offline), new Set(info.layouts.matchmaking));
  assert.deepEqual(objectiveOwnership(small, { objectiveStates: { 35: 'ally', 32: 'enemy' } }), { 35: 'ally' });
  assert.deepEqual(objectiveOwnership(large, { objectiveStates: { 35: 'ally', 32: 'enemy' } }), { 35: 'ally', 32: 'enemy' });
  assert.ok(hotspots(small, { objectiveStates: { 35: 'ally', 50: 'neutral' }, phaseRemainingSecs: 450 })
    .every(pin => pin.objectiveUid == null || uids(small).has(pin.objectiveUid)));
  const unavailable = buildMapBrief({ ...info, layouts: { '5v5': info.layouts['5v5'] } }, null, null, 'airbase', one);
  assert.deepEqual(unavailable.objectives, []);
  assert.deepEqual(hotspots(unavailable), []);
});
