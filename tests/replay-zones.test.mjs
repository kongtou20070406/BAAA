import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';

// zones.ts 只有类型导入，编译后可以直接从 data URL 导入
const source = await readFile(new URL('../src/replay/zones.ts', import.meta.url), 'utf8');
const code = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
const { matchZones } = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);

const square = [[0, 0], [10, 0], [10, 10], [0, 10]];
const map = {
  objectives: [1, 2, 3, 4, 5, 6].map(uid => ({ uid, name: `Zone ${uid}`, outline: square })),
  layouts: { matchmaking: [1, 2, 3, 4, 5], '1v1': [1, 2, 3], '2v2': [1, 2, 3], '3v3': [1, 2, 3, 4, 5, 6] },
};
const held = zones => zones.map(zone => ({ t: 10, zone, owner: 'alpha', players: [7] }));
const uids = zones => zones.map(z => z.uid);

test('the ranked layout is used when the replay does not say otherwise', () => {
  assert.deepEqual(uids(matchZones(map, held([1, 4]))), [1, 2, 3, 4, 5]);
  assert.deepEqual(uids(matchZones(map, [])), [1, 2, 3, 4, 5]);
});

test('the zone count from the replay picks the layout of that size', () => {
  assert.deepEqual(uids(matchZones(map, held([2]), 3)), [1, 2, 3]);
  assert.deepEqual(uids(matchZones(map, held([2]), 6)), [1, 2, 3, 4, 5, 6]);
});

test('captured zones must belong to the chosen layout', () => {
  // 6 号只在 3v3 布局里：个数对不上时取包含它的最小布局
  assert.deepEqual(uids(matchZones(map, held([6]), 5)), [1, 2, 3, 4, 5, 6]);
  // 没有布局包含全部记录时用排位布局加上记录里出现的
  const odd = { ...map, layouts: { matchmaking: [1, 2] } };
  assert.deepEqual(uids(matchZones(odd, held([5]))), [1, 2, 5]);
});

test('outlines come from the map', () => {
  const [zone] = matchZones(map, [], 5);
  assert.deepEqual(zone, { uid: 1, name: 'Zone 1', outline: square });
});
