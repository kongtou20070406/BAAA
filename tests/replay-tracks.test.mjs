import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';

// tracks.ts 没有导入，编译后可以直接从 data URL 导入
const source = await readFile(new URL('../src/replay/tracks.ts', import.meta.url), 'utf8');
const code = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
const { smoothTrack } = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`);

const flat = samples => samples.flat();
const rows = track => Array.from({ length: track.length / 4 }, (_, i) => Array.from(track.slice(i * 4, i * 4 + 4), v => Math.round(v * 100) / 100));

test('repeated positions inside a moving stretch are dropped, so the unit does not stop and go', () => {
  // 每秒约 14 米，夹着两个位置没变的采样
  const raw = flat([[0, 0, 0, 0], [1, 14, 0, 0], [1.8, 14, 0, 0], [2.6, 28, 0, 0], [3.4, 28, 0, 0], [4, 42, 0, 0]]);
  const { track, breaks } = smoothTrack(raw, 60);
  assert.deepEqual(rows(track), [[0, 0, 0, 0], [1, 14, 0, 0], [2.6, 28, 0, 0], [4, 42, 0, 0]]);
  assert.deepEqual(breaks, []);
});

test('a fast helicopter update is movement, not a teleport', () => {
  // 每秒 78 米：旧做法按 40 米判断瞬移，会原地停住再跳
  const raw = flat([[10, 0, 150, 0], [11, 78, 150, 0], [11.7, 78, 150, 0], [12, 156, 150, 0]]);
  const { track, breaks } = smoothTrack(raw, 200);
  assert.deepEqual(rows(track), [[10, 0, 150, 0], [11, 78, 150, 0], [12, 156, 150, 0]]);
  assert.deepEqual(breaks, []);
});

test('after a long stop the unit stays until shortly before it moves again', () => {
  const raw = flat([[0, 5, 0, 5], [6, 5, 0, 5], [20, 5, 0, 5], [30, 15, 0, 5]]);
  const { track, breaks } = smoothTrack(raw, 60);
  // 最后一个重复采样在 20 秒，早于 30 − 1 秒，于是停到 29 秒
  assert.deepEqual(rows(track), [[0, 5, 0, 5], [29, 5, 0, 5], [30, 15, 0, 5]]);
  assert.deepEqual(breaks, []);
});

test('a jump faster than the unit can move is a teleport: hold, then snap', () => {
  // 步兵走路之后 0.4 秒内移到 48 米外（进楼）
  const raw = flat([[0, 0, 0, 0], [1, 4, 0, 0], [1.4, 52, 3, 0], [2, 52, 3, 0]]);
  const { track, breaks } = smoothTrack(raw, 30);
  assert.deepEqual(rows(track), [[0, 0, 0, 0], [1, 4, 0, 0], [1.39, 4, 0, 0], [1.4, 52, 3, 0], [2, 52, 3, 0]]);
  assert.deepEqual(breaks.map(t => Math.round(t * 100) / 100), [1.4]);
});

test('a teleport after a long wait snaps at the time it happens', () => {
  // 下车：在载具里没有位置变化，60 秒后出现在 500 米外
  const raw = flat([[0, 0, 0, 0], [59.9, 0, 0, 0], [60, 500, 0, 0]]);
  const { track, breaks } = smoothTrack(raw, 30);
  assert.deepEqual(rows(track), [[0, 0, 0, 0], [59.9, 0, 0, 0], [59.99, 0, 0, 0], [60, 500, 0, 0]]);
  assert.deepEqual(breaks.map(t => Math.round(t * 100) / 100), [60]);
});

test('empty and single-sample tracks pass through', () => {
  assert.equal(smoothTrack([], 60).track.length, 0);
  assert.deepEqual(rows(smoothTrack([3, 1, 2, 3], 60).track), [[3, 1, 2, 3]]);
});
