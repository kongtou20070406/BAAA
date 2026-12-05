import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';
const source = await readFile(new URL('../src/shared/match-presentation.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext } }).outputText;
const { logStatus, matchSpecs, showOverlaySpecs, rosterSummary, waitingSummary } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);

test('log discovery distinguishes retrying, reading an empty folder and waiting for a match', () => {
  const log = { searching: false, dir: null, ready: false, error: null, file: null };
  assert.equal(logStatus({ ...log, searching: true }).needsDirectory, false);
  assert.equal(logStatus(log).needsDirectory, true);
  assert.match(logStatus({ ...log, dir: 'GameLogs', ready: true }).text, /等待游戏写入/);
  assert.match(logStatus({ ...log, dir: 'GameLogs', ready: true, file: 'game.log' }).text, /已就绪/);
  assert.match(logStatus({ ...log, ready: true, error: '权限不足' }).text, /权限不足/);
});

test('anonymous lobbies wait for the log and specializations come from this match report', () => {
  assert.equal(waitingSummary({ rosterKnown: false, phase: 'loading', connection: 'connected', players: [], pendingNames: {} }), '等待玩家连接');
  assert.equal(waitingSummary({ rosterKnown: false, phase: 'loading', connection: 'connected', players: [{id: 7}], pendingNames: { Ash: 'searching' } }), '已连接 2 人');
  const player = { id: 101, team: 'alpha' };
  assert.equal(showOverlaySpecs({ phase: 'waitingRoom', mode: 'ranked' }), false);
  const match = { matchId: 1, phase: 'ended' };
  assert.deepEqual(matchSpecs(player, match, null), []);
  assert.deepEqual(matchSpecs(player, match, { mode:'ranked', matchId: 2, specs: { 101: ['wrong match'] } }), []);
  assert.deepEqual(matchSpecs(player, match, { mode:'ranked', matchId: 1, specs: { 101: ['current'] } }), ['current']);
  assert.deepEqual(matchSpecs({ ...player, team: 'spectators' }, { phase: 'waitingRoom' }, null), []);
});

test('custom summary counts each side separately from spectators', () => {
  const match = { matchId: 1, rosterKnown: true, mode: 'custom', players: [{ team: 'alpha' }, { team: 'bravo' }, { team: 'bravo' }, { team: 'spectators' }] };
  assert.equal(rosterSummary(match), '自定义 · 1 v 2 · 旁观 1 人');
});
