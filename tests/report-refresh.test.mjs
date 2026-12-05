import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import vm from 'node:vm';
import ts from 'typescript';
import { compileScript, parse } from '@vue/compiler-sfc';
import { createRenderer, h, nextTick, ref, shallowRef } from 'vue';

const require = createRequire(import.meta.url);
const vue = require('vue');
const format = {};
vm.runInNewContext(ts.transpileModule(readFileSync(new URL('../src/shared/format.ts', import.meta.url), 'utf8'), {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true },
}).outputText, { exports: format, require: createRequire(new URL('../src/shared/format.ts', import.meta.url)) });
const renderer = createRenderer({
  createComment: () => ({}), insert() {}, remove() {}, parentNode() {}, nextSibling() {},
});
const flush = async () => { await nextTick(); await Promise.resolve(); await nextTick(); };
function component(file, engine, extra = {}) {
  const source = readFileSync(new URL(`../src/main/${file}.vue`, import.meta.url), 'utf8');
  const script = compileScript(parse(source).descriptor, { id: file }).content;
  const compiled = ts.transpileModule(script, { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } }).outputText;
  const exports = {};
  const modules = { ...extra };
  const composable = { ReportView: 'useMatchReplay', HistoryPanel: 'useHistoryReplayStatus', PlayerDetailView: 'player-fight-sync' }[file];
  if (composable) {
    const replay = {};
    const source = readFileSync(new URL(`../src/main/${composable}.ts`, import.meta.url), 'utf8');
    vm.runInNewContext(ts.transpileModule(source, {compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }}).outputText,
      { exports: replay, require: id => id === 'vue' ? vue : engine });
    modules[`./${composable}`] = replay;
  }
  vm.runInNewContext(compiled, { exports, require: id => id === 'vue' ? vue : id.endsWith('/engine') ? engine : id.endsWith('/format') ? format : (modules[id] ?? {}),
    getComputedStyle: () => ({ getPropertyValue: () => '#ffffff' }), document: { documentElement: {} },
    window: { setTimeout, clearTimeout, matchMedia: () => ({ matches: false }) },
  });
  return { ...exports.default, render: () => null };
}
const snapshotData = () => ({ archive: { seq: 1, pending: 0 }, current: { matchId: 456, phase: 'inGame' }, ui: {} });

test('the history toolbar opens the selected match file and ignores resolutions after switching matches', async () => {
  const selected = ref(1001);
  const requests = [], opened = [], imports = [];
  const toolbar = component('HistoryLogToolbar', {
    useSnapshot: () => shallowRef(snapshotData()), errorText: String,
    commands: {
      locateMatchFile: id => new Promise(resolve => requests.push({id, resolve})),
      revealFileLocation: path => { opened.push(path); },
      pickLogFiles: async () => [], importHistory: files => { imports.push(files); },
    },
  });
  const app = renderer.createApp({ render: () => h(toolbar, {matchId:selected.value}) });
  app.mount({});
  try {
    const state = app._instance.subTree.component.setupState;
    const first = state.reveal();
    selected.value = 1002;
    await flush();
    requests[0].resolve({kind:'gameLog', path:'old.log'}); await first;
    assert.deepEqual(opened, []);
    const second = state.reveal();
    assert.deepEqual(requests.map(r => r.id), [1001, 1002]);
    requests[1].resolve({kind:'report', path:'fight_1002.json'}); await second;
    assert.deepEqual(opened, ['fight_1002.json']);
    assert.match(state.message.text, /JSON/);
    await state.importLogs(true);
    assert.deepEqual(imports, []);
  } finally { app.unmount(); }
});

test('saving a note preserves edits made in flight and ignores completion on another player', async () => {
  const player = ref(101);
  const pending = [];
  const saved = new Map();
  const panel = component('PlayerDetailView', {
    useSnapshot: () => shallowRef(snapshotData()),
    commands: {
      setNote: (id, body) => new Promise(resolve => pending.push(() => { saved.set(id, body); resolve(); })),
      playerFights: async () => [],
      playerDetail: async id => ({ profile: {}, fetchedAt: Date.now(), note: { body: saved.get(id) ?? '' } }),
    },
  }, { '../shared/useNow': { useNow: () => ref(0) } });
  const app = renderer.createApp({ render: () => h(panel, { id: player.value }) });
  app.mount({});
  try {
    await flush();
    const state = app._instance.subTree.component.setupState;
    state.noteDraft = 'first';
    const first = state.saveNote();
    state.noteDraft = 'second';
    pending.shift()(); await first;
    assert.equal(state.noteDraft, 'second');
    assert.equal(state.noteDirty, true);
    assert.equal(state.noteMessage, null);
    const second = state.saveNote();
    player.value = 102; await flush();
    state.noteDraft = 'another player';
    pending.shift()(); await second;
    assert.equal(saved.get(101), 'second');
    assert.equal(state.noteDraft, 'another player');
    assert.equal(state.noteDirty, true);
    assert.equal(state.noteMessage, null);
    player.value = 101; await flush();
    assert.equal(state.noteDraft, 'second');
    assert.equal(state.noteDirty, false);
    player.value = 102; await flush();
    assert.equal(state.noteDraft, 'another player');
    assert.equal(state.noteDirty, true);
  } finally { app.unmount(); }
});

test('opening a player refreshes missing or day-old data once and keeps manual refresh available', async () => {
  const player = ref(101);
  const hit = ref(null);
  const snapshot = shallowRef(snapshotData());
  const profiles = new Map([[101, Date.now()], [102, Date.now() - 86_400_000]]);
  const requested = [], archived = [], summaries = [], saved = [], pending = new Map();
  const panel = component('PlayerDetailView', {
    useSnapshot: () => snapshot, errorText: String,
    commands: {
      playerDetail: async id => profiles.has(id) ? { profile: {}, fetchedAt: profiles.get(id) } : null,
      saveBatracePlayer: async entry => { saved.push(entry.id); },
      refreshPlayer: id => new Promise(resolve => {
        requested.push(id);
        pending.set(id, () => { profiles.set(id, Date.now()); resolve(); });
      }),
      syncPlayerFights: async (id, limit) => { archived.push([id, limit]); },
      lookupStrength: async id => { summaries.push(id); },
    },
  }, { '../shared/useNow': { useNow: () => ref(0) }, '../shared/player-display': { ratingMode: () => 'strength' } });
  const mount = () => {
    const app = renderer.createApp({ render: () => h(panel, { id: player.value, searchHit: hit.value }) });
    app.mount({});
    return app;
  };
  let app = mount();
  try {
    await flush();
    hit.value = { id: 101 }; await flush();
    assert.deepEqual(saved, [101]);
    assert.deepEqual(requested, [], 'fresh local and online selections reuse the cached profile');
    player.value = 102; hit.value = null; await flush();
    assert.deepEqual(requested, [102]);
    snapshot.value = { ...snapshot.value, archive: { seq: 2 } }; await flush();
    app.unmount(); app = mount(); await flush();
    assert.deepEqual(requested, [102], 'reopening joins the same pending refresh');
    pending.get(102)(); await flush();
    player.value = 103; await flush();
    assert.deepEqual(requested, [102, 103]);
    pending.get(103)(); await flush();
    player.value = 102; await flush();
    assert.deepEqual(requested, [102, 103], 'successful refresh updates the freshness window');
    const manual = app._instance.subTree.component.setupState.refresh(102);
    pending.get(102)(); await manual;
    assert.deepEqual(archived, [[102, 20], [103, 20], [102, 20]]);
    assert.deepEqual(summaries, [102, 103, 102]);
  } finally { app.unmount(); }
});

test('saving timeline height or receiving a profile snapshot does not reload match history', async () => {
  const snapshot = shallowRef(snapshotData());
  let loads = 0;
  const history = component('HistoryPanel', { useSnapshot: () => snapshot, commands: {
    matchHistory: async () => { loads++; return [{ matchId: 123, report: { state: 'ready' } }]; },
  } }, { './navigation': { selectedMatch: ref(null), historyPlayer: ref(null), historyQuery: ref(''), historyLimit: ref(100), historyPageSize: 100 } });
  const app = renderer.createApp(history);
  app.mount({});
  try {
    await flush();
    assert.equal(loads, 1);
    snapshot.value = { ...structuredClone(snapshot.value), ui: { 'ui.sortie': { height: 920 } } };
    await flush();
    snapshot.value = structuredClone(snapshot.value);
    await flush();
    assert.equal(loads, 1);
    snapshot.value = { ...snapshot.value, archive: { seq: 2, pending: 0 } };
    await flush();
    assert.equal(loads, 2);
    snapshot.value = { ...snapshot.value, current: { matchId: 456, phase: 'ended' } };
    await flush();
    assert.equal(loads, 3);
  } finally { app.unmount(); }
});

test('same-match row refresh keeps the report mounted and its selection; a new match resets it', async () => {
  const snapshot = shallowRef(snapshotData());
  const row = ref({ matchId: 123, report: { state: 'ready' } });
  let loads = 0;
  let finishDownload;
  let localReads = 0;
  let localReplay = null;
  const revealedPaths = [];
  let finishOlderLoad;
  const archivedReplay = shallowRef(null);
  let listLoads = 0;
  let finishList;
  const report = component('ReportView', { useSnapshot: () => snapshot, archivedReplay, commands: {
    matchReport: async id => {
      loads++;
      if (loads === 2) await new Promise(resolve => { finishOlderLoad = resolve; });
      return { analysis: { matchId: id } };
    },
    matchDestructions: async id => {
      listLoads++;
      if (listLoads === 3) await new Promise(resolve => { finishList = resolve; });
      return {matchId:id, players:[], deathCount:2, updatedUnitValues:listLoads === 5};
    },
    matchReplay: async () => { localReads++; return localReplay; },
    revealFileLocation: async path => { revealedPaths.push(path); },
    downloadReplay: id => new Promise(resolve => { finishDownload = () => resolve({matchId: id, players: []}); }),
  } }, { './report-chart': { useReportPalette: () => ({ palette: ref({}), customEnabled: ref(false) }) },
    '../shared/usePlayerValues': { usePlayerValues: () => ref({}) },
    '../shared/usePlayerRatings': { usePlayerRatings: () => ref({}) } });
  const app = renderer.createApp({ render: () => h(report, { id: row.value.matchId, row: row.value }) });
  app.mount({});
  try {
    await flush();
    const state = app._instance.subTree.component.setupState;
    const initialView = state.view;
    assert.equal(state.destructions.deathCount, 2);
    assert.equal(state.replayOpen, false);
    assert.equal(localReads, 0);
    state.toggleReplay();
    await flush();
    assert.equal(state.replayOpen, true);
    assert.equal(localReads, 1);
    assert.equal(state.replay, null);
    state.selectedRange = [60, 600];
    state.expanded = 999;
    row.value = structuredClone({ matchId: 123, report: { state: 'ready' } });
    await flush();
    assert.equal(loads, 1);
    assert.equal(state.view, initialView);
    assert.deepEqual(state.selectedRange, [60, 600]);
    assert.equal(state.expanded, 999);
    snapshot.value = { ...snapshot.value, archive: { seq: 2 } };
    await flush();
    assert.equal(loads, 2);
    assert.deepEqual(state.selectedRange, [60, 600]);
    archivedReplay.value = { matchId: 123 };
    await flush();
    assert.equal(loads, 3);
    assert.deepEqual(state.selectedRange, [60, 600]);
    const viewWithReplay = state.view;
    finishOlderLoad();
    await flush();
    assert.equal(state.view, viewWithReplay);
    const download = state.readReplay('download');
    row.value = { matchId: 124, report: { state: 'ready' } };
    await flush();
    finishDownload();
    await download;
    archivedReplay.value = { matchId: 123 };
    await flush();
    assert.equal(state.replay, null);
    finishList(); await flush();
    assert.equal(listLoads, 4);
    assert.equal(state.replayOpen, false);
    assert.equal(state.destructions.matchId, 124);
    assert.equal(loads, 4);
    assert.equal(state.selectedRange, null);
    assert.equal(state.expanded, null);
    assert.equal(state.view.analysis.matchId, 124);
    await state.loadDestructions(); await flush();
    assert.equal(loads, 5, 'newly archived unit prices refresh the report');
    assert.equal(listLoads, 5, 'refreshing prices does not fetch metadata again');
    await state.revealReplay();
    assert.equal(state.replayError, '本机未找到本场回放。');
    assert.deepEqual(revealedPaths, []);
    localReplay = { matchId: 124, players: [], path: '124.replay.zip' };
    await state.revealReplay();
    assert.deepEqual(revealedPaths, ['124.replay.zip']);
    assert.equal(state.replayOpen, false, 'locating the replay leaves the viewer collapsed');
  } finally { app.unmount(); }
});

test('history refresh keeps all requested pages when it overtakes an outstanding load', async () => {
  const snapshot = shallowRef(snapshotData());
  const archivedReplay = shallowRef(null);
  const selectedMatch = ref(null);
  const source = Array.from({ length: 650 }, (_, matchId) => ({ matchId, report: { state: 'ready' } }));
  let hold = false;
  let release;
  const history = component('HistoryPanel', { useSnapshot: () => snapshot, archivedReplay, commands: {
    matchHistory: async (limit, offset) => {
      assert.ok(limit <= 500);
      const page = source.slice(offset, offset + limit);
      if (hold) { hold = false; await new Promise(resolve => { release = resolve; }); }
      return page;
    },
  } }, { './navigation': { selectedMatch, historyPlayer: ref(null), historyQuery: ref(''), historyLimit: ref(100), historyPageSize: 100 } });
  const app = renderer.createApp(history);
  app.mount({});
  try {
    await flush();
    const state = app._instance.setupState;
    assert.equal(state.reportText(source[0]), '有战报');
    archivedReplay.value = { matchId: source[0].matchId };
    assert.equal(state.reportText(source[0]), '有回放');
    assert.equal(state.reportText(source[1]), '有战报');
    assert.equal(state.reportText({ ...source[0], report: { state: 'cancelled' } }), '取消');
    for (let i = 1; i < 5; ++i) await state.load(true);
    selectedMatch.value = 550;
    hold = true;
    const more = state.load(true);
    source.unshift({ matchId: 999, report: { state: 'ready' } });
    snapshot.value = { ...snapshot.value, archive: { seq: 2 } };
    await flush();
    release(); await more;
    assert.equal(state.rows.length, 600);
    assert.equal(state.rows[0].matchId, 999);
    assert.equal(state.selectedRow.matchId, 550);
    await state.load(true);
    assert.equal(state.rows.length, 651);
    assert.equal(state.exhausted, true);
  } finally { app.unmount(); }
});
