import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';
const source = await readFile(new URL('../src/shared/air-timers.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
const { READY_LINGER_MS, chipState, clock, delayTitle, justReady, shortPlane } =
  await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);

// F-15E 默认挂载：无损 1:00，打空 9:28，阵亡 23:41。
const delays = { unscathed: 60, outOfAmmo: 568, destroyed: 1421 };
const T0 = 1_000_000;
const timer = (reason, startedAt, secs) => ({ reason, startedAt, readyAt: startedAt + secs * 1000 });

test('a chip shows the timer that finishes first and how far along it is', () => {
  const timers = [timer('destroyed', T0, 1421), timer('returned', T0 + 10_000, 568)];
  const state = chipState(timers, 2, T0 + 20_000);
  assert.deepEqual([state.available, state.nextIn, state.nextReason, state.justReady], [0, 558, 'returned', false]);
  assert.ok(Math.abs(state.progress - 10 / 568) < 1e-9);
  // 一张卡两架、只有一架在等
  assert.equal(chipState(timers.slice(0, 1), 2, T0 + 1000).available, 1);
  assert.deepEqual(chipState([], 2, T0), { available: 2, nextIn: null, nextReason: null, progress: 0, justReady: false });
});

test('a finished timer shows ready for a while', () => {
  const timers = [timer('returned', T0, 60)];
  const done = T0 + 60_000;
  const state = chipState(timers, 1, done + 1000);
  assert.deepEqual([state.available, state.nextIn, state.justReady], [1, null, true]);
  assert.equal(chipState(timers, 1, done + READY_LINGER_MS).justReady, false);
});

test('clock and tooltip text', () => {
  assert.deepEqual([0, 59, 60, 568, 1421, 2760].map(clock), ['0:00', '0:59', '1:00', '9:28', '23:41', '46:00']);
  const mine = delayTitle('F-15E Strike Eagle', delays, { cost: 465, options: ['4x AIM-120 AMRAAM', '2x Mk.84 2000lb'] });
  assert.ok(mine.startsWith('F-15E Strike Eagle · 465 分\n4x AIM-120 AMRAAM + 2x Mk.84 2000lb\n无损返场 1:00 · 弹药耗尽 9:28 · 阵亡 23:41'));
  assert.ok(mine.includes('自动记录'));
  assert.ok(!mine.includes('左键'));
});

test('ready notes list the cards whose timer has just finished, by short name', () => {
  const cards = [
    { key: 'own:0', name: 'F-15E Strike Eagle', timers: [timer('returned', T0, 60)] },
    { key: 'own:1', name: 'Su-35S', timers: [timer('destroyed', T0, 600)] },
    { key: 'own:2', name: 'F-22 Raptor', timers: [] },
  ];
  const done = T0 + 60_000;
  assert.deepEqual(justReady(cards, done - 1), []);
  assert.deepEqual(justReady(cards, done).map(c => shortPlane(c.name)), ['F-15E']);
  assert.deepEqual(justReady(cards, done + READY_LINGER_MS), []);
  assert.deepEqual(['F/A-18C Hornet', 'AV-8B Harrier II Plus', 'MiG-31K (S)', 'Su-35S'].map(shortPlane), ['F/A-18C', 'AV-8B+', 'MiG-31K核', 'Su-35S']);
});
