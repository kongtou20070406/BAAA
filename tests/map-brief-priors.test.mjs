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

const { buildMapBrief, resolveBriefPerspective, TERRAIN_CLASS } =
  await vite.ssrLoadModule('/src/shared/map-brief.ts');
const readAsset = (path) => readFile(new URL(path, import.meta.url));
const readJson = async (path) => JSON.parse(await readAsset(path));
const sides = ['alpha', 'bravo'];
const roles = { recon: 'recon', airDefense: 'sam_supply' };
const distance = (a, b) => Math.hypot(a.x - b.x, a.z - b.z);

function vertexMean({ uid, name, outline }) {
  const sum = outline.reduce(([sx, sz], [x, z]) => [sx + x, sz + z], [0, 0]);
  return { uid, name, x: sum[0] / outline.length, z: sum[1] / outline.length };
}

test('M5 priors cover the exact 22-map index and render side-specific anchors', async (t) => {
  const [index, packed] = await Promise.all([
    readJson('../public/replay-maps/index.json'),
    readAsset('../src/shared/gnn-anchors.json'),
  ]);
  assert.ok(packed.length >= 15000 && packed.length <= 35000, `unexpected prior size ${packed.length}`);
  const data = JSON.parse(packed);
  assert.equal(index.length, 22);
  assert.deepEqual(Object.keys(data).sort(), index.map(({ slug }) => slug).sort());

  for (const { slug } of index) {
    await t.test(slug, async () => {
      const base = `../public/replay-maps/${slug}`;
      const [info, heights] = await Promise.all([readJson(`${base}/map.json`), readAsset(`${base}/terrain-heights.bin`)]);
      const brief = buildMapBrief(info, new Int16Array(heights.buffer, heights.byteOffset, heights.length / 2), null, slug);
      const { xmin, xmax, zmin, zmax } = info.bounds;
      const objectives = info.objectives
        .filter(({ uid }) => info.layouts.matchmaking.includes(uid))
        .map(vertexMean);
      assert.deepEqual(Object.keys(data[slug]).sort(), sides);
      assert.ok(brief.priorsBySide, 'expected both side lists');
      assert.ok(brief.anchors.every(a => a.priorScore === undefined));
      for (const obj of objectives) {
        const recon = brief.anchors.find(a => a.kind === 'recon' && a.objectiveUid === obj.uid);
        assert.ok(recon, `${obj.name}: missing geometric recon`);
        const nearest = Math.min(...objectives.map(o => distance(o, recon)));
        assert.ok(nearest >= 180 && nearest <= 420, `${obj.name}: nearest objective is ${nearest} wu away`);
        assert.ok(Math.abs(distance(obj, recon) - nearest) < 1e-6, `${obj.name}: wrong geometric objective`);
      }

      const ids = new Set(brief.anchors.map(({ id }) => id));
      for (const side of sides) {
        const raw = data[slug][side];
        const rendered = brief.priorsBySide[side];
        assert.deepEqual(Object.keys(raw).sort(), Object.keys(roles).sort());
        assert.equal(rendered.length, 10, side);
        for (const { id } of rendered) {
          assert.ok(typeof id === 'string' && id.trim(), `${side}: missing UI anchor ID`);
          assert.ok(!ids.has(id), `${side}: duplicate UI anchor ID ${id}`);
          ids.add(id);
        }

        for (const [role, kind] of Object.entries(roles)) {
          const label = `${side}/${role}`;
          const anchors = raw[role].map(([x, z, score, objective, tags]) => ({ x, z, score, objective, tags }));
          const markers = rendered.filter((anchor) => anchor.kind === kind);
          assert.equal(anchors.length, 5, label);
          assert.equal(markers.length, 5, label);

          for (const [i, anchor] of anchors.entries()) {
            const where = `${label} #${i + 1}`;
            const { x, z, score, objective, tags } = anchor;
            assert.ok(Number.isFinite(x) && x >= xmin && x <= xmax, `${where}: x out of bounds`);
            assert.ok(Number.isFinite(z) && z >= zmin && z <= zmax, `${where}: z out of bounds`);
            assert.ok(Number.isFinite(score), `${where}: expected a finite logit`);
            assert.ok(i === 0 || anchors[i - 1].score >= score, `${where}: logits out of order`);
            assert.ok(Array.isArray(tags) && tags.every(t => ['road', 'forest', 'elev', 'level', 'low'].includes(t)),
              `${where}: malformed terrain tags`);
            assert.equal(tags.filter(t => ['elev', 'level', 'low'].includes(t)).length, 1, where);
            for (const previous of anchors.slice(0, i)) {
              assert.ok(distance(previous, anchor) >= 160, `${where}: NMS distance below 160 wu`);
            }

            const annotated = objectives.find(({ name }) => name === objective);
            assert.ok(annotated, `${where}: expected a matchmaking objective, got ${objective}`);
            const nearestDistance = Math.min(...objectives.map((obj) => distance(obj, anchor)));
            assert.ok(distance(annotated, anchor) <= nearestDistance + 1e-6,
              `${where}: ${objective} is not the nearest matchmaking objective`);

            const marker = markers.find((a) => Math.abs(a.x - x) <= 0.5 && Math.abs(a.z - z) <= 0.5);
            assert.ok(marker, `${where}: missing rendered marker at (${x}, ${z})`);
            assert.equal(marker.objectiveUid, annotated.uid, where);
            assert.equal(marker.objectiveName, objective, where);
            assert.equal(marker.priorScore, score, where);
            for (const [actual, expected] of [
              [marker.nx, (marker.x - xmin) / (xmax - xmin)],
              [marker.nz, (marker.z - zmin) / (zmax - zmin)],
            ]) {
              assert.ok(actual >= 0 && actual <= 1 && Math.abs(actual - expected) < 0.001,
                `${where}: invalid normalized coordinate ${actual}, expected ${expected}`);
            }
          }
        }
      }

      for (const kind of Object.values(roles)) {
        const positions = (side) => brief.priorsBySide[side].filter((a) => a.kind === kind)
          .map(({ x, z }) => `${x},${z}`).sort();
        assert.notDeepEqual(positions('alpha'), positions('bravo'), `${kind}: both sides show the same positions`);
      }
    });
  }
});

test('M5 resolves perspective and enemy status from team, manual override and flip', () => {
  const cases = [
    ['alpha', null, false, 'alpha', false],
    ['alpha', null, true, 'bravo', true],
    ['bravo', null, false, 'bravo', false],
    ['bravo', null, true, 'alpha', true],
    ['alpha', 'bravo', false, 'bravo', true],
    ['alpha', 'bravo', true, 'alpha', false],
    ['bravo', 'alpha', false, 'alpha', true],
    ['bravo', 'alpha', true, 'bravo', false],
    ...['spectators', null].flatMap((self) => [
      [self, null, false, 'alpha', false],
      [self, null, true, 'bravo', true],
      [self, 'bravo', false, 'bravo', false],
      [self, 'bravo', true, 'alpha', true],
    ]),
  ];
  for (const [self, manual, flipped, perspectiveSide, isEnemy] of cases) {
    assert.deepEqual(resolveBriefPerspective(self, manual, flipped), { perspectiveSide, isEnemy },
      JSON.stringify({ self, manual, flipped }));
  }
});

test('geometric recon stays 180–420 wu from its objective and favors a nearby west road', () => {
  const center = { x: 2000, z: -2000 };
  const info = {
    scene: 'Synthetic Flat',
    size: [4000, 4000],
    bounds: { xmin: 0, xmax: 4000, zmin: -4000, zmax: 0 },
    objectives: [
      { uid: 1, name: 'Center', outline: [[1940, -2060], [2060, -2060], [2060, -1940], [1940, -1940]] },
    ],
    layouts: { matchmaking: [1] },
  };
  const width = 200;
  const height = 200;
  const open = new Uint8Array(width * height).fill(TERRAIN_CLASS.open);
  const westRoad = open.slice();
  // One road cell keeps surrounding open cover and line of sight equal to the control.
  westRoad[100 * width + 82] = TERRAIN_CLASS.road;

  const recon = (pixels) => buildMapBrief(info, null, {
    pixels, width, height, sceneToPixel: [1 / 20, 0, 1 / 20, height],
  }).anchors.find(({ kind }) => kind === 'recon');
  const noRoad = recon(open);
  const withRoad = recon(westRoad);
  for (const anchor of [noRoad, withRoad]) {
    assert.ok(anchor, 'expected a geometric recon marker');
    const radius = distance(anchor, center);
    assert.ok(radius >= 180 && radius <= 420, `recon distance ${radius} wu outside the 180–420 wu band`);
  }
  assert.deepEqual(recon(westRoad), withRoad);
  assert.equal(Math.round(distance(noRoad, center)), 346, 'flat control should prefer the empirical median');
  const cellCenter = { x: 1650, z: -1990 };
  assert.ok(distance(noRoad, cellCenter) > 70, 'open control should start outside the west road neighborhood');
  assert.match(withRoad.coverTag, /贴路/);
  assert.ok(withRoad.x < center.x && distance(withRoad, cellCenter) <= 70,
    `adding a west road should pull recon toward it (x ${noRoad.x} → ${withRoad.x})`);
});
