import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';
const source = await readFile(new URL('../src/shared/roster.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
const { archiveBadges, authorPlayerId, currentRelations, overlayItems, playerLabels, rosterGroups } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);
const match = { rosterKnown: false, selfTeam: null, players: [] };
test('only confirmed active teammates and opponents receive a relation', () => {
  const active = { rosterKnown: true, selfTeam: 'bravo', phase: 'inBattle', players: [
    { id: 1, team: 'bravo', isSelf: true }, { id: 2, team: 'bravo' },
    { id: 3, team: 'alpha' }, { id: 4, team: 'spectators' },
  ] };
  assert.deepEqual([...currentRelations(active)], [[2, '队友'], [3, '对手']]);
  for (const change of [{ phase: 'ended' }, { rosterKnown: false }, { selfTeam: 'spectators' }, { selfTeam: null }]) {
    assert.equal(currentRelations({ ...active, ...change }).size, 0);
  }
});
test('an anonymous lobby has no inferred players', () => {
  assert.deepEqual(rosterGroups(match), []);
});
test('missing log names never render as IDs', () => {
  const m = { ...match, rosterKnown: true, selfTeam: 'alpha', players: [{ id: 345678, team: 'alpha', name: null, logName: null, profile: null }] };
  let row = rosterGroups(m)[0].players[0];
  assert.equal(row.name,'资料读取中');
  m.players[0].name='Confirmed Raven';
  row = rosterGroups(m)[0].players[0]; assert.equal(row.name,'Confirmed Raven');
  assert.equal(rosterGroups(m).flatMap(g => g.players).length,1);
});
test('archive badges prefer the current player and fall back to cached data', () => {
  const cached = { level: 24, rating: 2100 };
  const profile = { level: 25, rating: 2200 };
  const current = { ...match, players: [{ id: 301, profile, traceCount: 0 }] };
  assert.deepEqual(archiveBadges(301, current, cached, 4), { labels: [], profile, traceCount: 0 });
  assert.deepEqual(archiveBadges(301, match, cached, 4), { labels: [], profile: cached, traceCount: 4 });
});

const connecting = (extra = {}) => ({ ...match, connection: 'connected', phase: 'loading', inferredParties: [],
  connectingNames: ['Ash', 'Birch', 'Cedar'], pendingNames: { Birch: 'searching', Cedar: 'missing' },
  players: [{ id: 11, name: 'Ash', logName: 'Ash', team: null, profile: null }], ...extra });
const overlay = m => overlayItems(m, rosterGroups(m));
const rowKeys = m => overlay(m).filter(i => i.kind === 'player').map(i => i.key);

test('frequent teammates appear before self connects and the official roster can move them', () => {
  const m = connecting({ inferredTeammates: [11], inferredParties: [], pendingNames: {} });
  assert.deepEqual(overlay(m).map(i => i.kind === 'head' ? i.group.title : i.name), ['推测我方', 'Ash']);
  m.players.push({ id: 12, name: 'Birch', logName: 'Birch', team: null, isSelf: true });
  m.inferredParties = [[11, 12]];
  assert.deepEqual(rowKeys(m), ['row:ash', 'row:birch']);
  m.rosterKnown = true; m.selfTeam = 'bravo'; m.players[0].team = 'alpha'; m.players[1].team = 'bravo';
  assert.deepEqual(overlay(m).map(i => i.kind === 'head' ? i.group.title : i.name), ['我方', 'Birch', '敌方', 'Ash']);
});

test('the overlay lists identified and name-only connections as rows in connection order', () => {
  const items = overlay(connecting());
  assert.deepEqual(items.map(i => [i.kind, i.kind === 'head' ? i.count : i.name, i.pending ?? null]), [
    ['head', 3, null], ['player', 'Ash', null], ['player', 'Birch', 'searching'], ['player', 'Cedar', 'missing'],
  ]);
  assert.equal(items[1].player.id, 11);
  assert.equal(items[2].player, null);
  // 只有昵称时也要有“待分队”这一组。
  assert.deepEqual(overlay(connecting({ players: [], pendingNames: { Ash: 'searching' }, connectingNames: ['Ash'] })).map(i => i.kind), ['head', 'player']);
});

test('a player keeps one overlay row from first connection to the official roster', () => {
  const before = rowKeys(connecting());
  // 查到账号：Birch 从待确认变成临时玩家，行不换。
  const found = connecting({ pendingNames: { Cedar: 'missing' }, players: [
    { id: 11, name: 'Ash', logName: 'Ash', team: null, profile: null },
    { id: 12, name: 'BIRCH from profile', logName: 'Birch', team: null, profile: null },
  ] });
  assert.deepEqual(rowKeys(found), before);
  // 正式名单：分到两队，Cedar 才有账号，仍是原来那三行。
  const listed = { ...found, rosterKnown: true, selfTeam: 'alpha', phase: 'deployment', connectingNames: [], pendingNames: {},
    players: [
      { id: 13, name: 'Cedar', logName: 'Cedar', team: 'alpha', profile: null },
      { id: 11, name: 'Ash', logName: 'Ash', team: 'bravo', profile: null },
      { id: 12, name: 'Birch', logName: 'Birch', team: 'bravo', profile: null },
    ] };
  assert.deepEqual(rowKeys(listed).sort(), [...before].sort());
  assert.deepEqual(overlay(listed).map(i => i.kind === 'head' ? i.group.title : i.name), ['我方', 'Cedar', '敌方', 'Ash', 'Birch']);
});

test('players sharing a nickname get separate overlay rows', () => {
  const twins = { ...match, rosterKnown: true, selfTeam: 'alpha', phase: 'deployment', connection: 'connected',
    connectingNames: [], pendingNames: {}, players: [
      { id: 21, name: 'Twin', logName: 'Twin', team: 'alpha', profile: null },
      { id: 22, name: 'Twin', logName: 'twin', team: 'bravo', profile: null },
      { id: 23, name: null, logName: null, team: 'bravo', profile: null },
    ] };
  assert.deepEqual(rowKeys(twins), ['player-21', 'player-22', 'player-23']);
});

test('name-only rows disappear once the match is over or the connection is lost', () => {
  for (const change of [{ phase: 'ended' }, { connection: 'disconnected' }]) {
    assert.deepEqual(overlay(connecting({ ...change })).map(i => i.kind === 'head' ? i.count : i.name), [1, 'Ash']);
  }
});

test('the author badge follows the account in the log roster', () => {
  const other = { symbol: '车', detail: '示例' };
  const author = { symbol: '作', detail: '是作者哟=w=' };
  const labels = { [authorPlayerId]: [other] };
  const players = [
    { id: authorPlayerId, name: 'Renamed', team: 'bravo' },
    { id: 301, name: 'Renamed', isSelf: true, team: 'bravo' },
  ];
  const official = rosterGroups({ ...match, rosterKnown: true, players, labels })[0].players;
  assert.deepEqual(official.map(p => p.labels), [[author, other], []]);
  assert.deepEqual(playerLabels(authorPlayerId, undefined), [author]);
});
