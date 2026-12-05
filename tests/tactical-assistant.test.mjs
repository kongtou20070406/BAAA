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

const { buildMapBrief, EDGE_ETA_DISCLAIMER, formatEta, matchMapIndexEntry } = await vite.ssrLoadModule('/src/shared/map-brief.ts');
const {
  createManualTimer,
  createRadarPacer,
  evaluateRadarPacer,
  isManualTimerDone,
  manualTimerRemainingSecs,
  pruneExpiredTimers,
  toggleRadarPacer,
} = await vite.ssrLoadModule('/src/shared/tactical-timers.ts');
const { prepareScene } = await vite.ssrLoadModule('/src/replay/scene.ts');
const { analyzeReplaySelfCoaching } = await vite.ssrLoadModule('/src/main/replay-audit.ts');

test('map-brief computes matchmaking objectives, elevation ranking, and explicit edge-lower-bound ETAs on real Baltiisk data', async () => {
  const index = JSON.parse(await readFile(new URL('../public/replay-maps/index.json', import.meta.url), 'utf8'));
  const entry = matchMapIndexEntry(index, 'Baltiisk');
  assert.equal(entry?.slug, 'baltiisk');
  assert.equal(matchMapIndexEntry(index, 'Central Village_network')?.slug, 'central-village');
  assert.equal(matchMapIndexEntry(index, 'oil-refinery')?.scene, 'Oil refinery');
  assert.equal(matchMapIndexEntry(index, 'Air'), null);

  const mapJson = JSON.parse(await readFile(new URL('../public/replay-maps/baltiisk/map.json', import.meta.url), 'utf8'));
  const binBuf = await readFile(new URL('../public/replay-maps/baltiisk/terrain-heights.bin', import.meta.url));
  const rawHeights = new Int16Array(binBuf.buffer, binBuf.byteOffset, binBuf.byteLength / 2);

  const brief = buildMapBrief(mapJson, rawHeights);
  assert.equal(brief.scene, 'Baltiisk');
  assert.equal(brief.etaDisclaimer, EDGE_ETA_DISCLAIMER);
  assert.match(brief.etaDisclaimer, /地图边缘估算下界/);
  assert.equal(brief.objectives.length, mapJson.layouts.matchmaking.length);
  assert.ok(brief.elevationSummary && brief.elevationSummary.spanM > 5);
  assert.ok(brief.shortestLinks.length > 0);

  // 高程按降序排列，且下界耗时满足 战机 <= 直升机 <= 轮式 <= 履带
  for (let i = 0; i < brief.objectives.length; i++) {
    const o = brief.objectives[i];
    assert.ok(o.edgeLowerBound.jetSec <= o.edgeLowerBound.heliSec);
    assert.ok(o.edgeLowerBound.heliSec <= o.edgeLowerBound.wheeledSec);
    assert.ok(o.edgeLowerBound.wheeledSec <= o.edgeLowerBound.trackedSec);
    if (i > 0 && brief.objectives[i - 1].elevationM != null && o.elevationM != null) {
      assert.ok(brief.objectives[i - 1].elevationM >= o.elevationM);
    }
  }
  assert.equal(formatEta(45), '45s');
  assert.equal(formatEta(125), '2:05');
});

test('passive radar pacer transitions idle -> safe -> warn (15s) -> urgent (25s) and manual timers prune after expiry', () => {
  const t0 = 1_000_000;
  let pacer = createRadarPacer();
  assert.equal(evaluateRadarPacer(pacer, t0).stage, 'idle');

  pacer = toggleRadarPacer(pacer, t0);
  assert.equal(evaluateRadarPacer(pacer, t0 + 5_000).stage, 'safe');
  assert.equal(evaluateRadarPacer(pacer, t0 + 15_000).stage, 'warn');
  assert.equal(evaluateRadarPacer(pacer, t0 + 25_000).stage, 'urgent');

  pacer = toggleRadarPacer(pacer, t0 + 26_000);
  assert.equal(evaluateRadarPacer(pacer, t0 + 26_000).stage, 'idle');

  const timer = createManualTimer('反炮移位', 45, t0);
  assert.equal(manualTimerRemainingSecs(timer, t0 + 10_000), 35);
  assert.equal(isManualTimerDone(timer, t0 + 44_999), false);
  assert.equal(isManualTimerDone(timer, t0 + 45_000), true);
  assert.equal(pruneExpiredTimers([timer], t0 + 50_000, 10).length, 1);
  assert.equal(pruneExpiredTimers([timer], t0 + 56_000, 10).length, 0);
});

test('replay self-coaching audit computes radar duty cycle, radar-ON deaths, and vision-gap deaths', () => {
  const scene = prepareScene({
    format: 1,
    match: 999123,
    client: '1.3.0.1',
    map: null,
    mapName: 'AuditArena',
    duration: 200,
    winner: 'bravo',
    players: [
      { id: 1, name: 'Self', team: 'alpha' },
      { id: 2, name: 'Enemy', team: 'bravo' },
    ],
    hasRadarTelemetry: true,
    units: [
      // 己方防空雷达 #12 Pantsir：0s 出生，10s 开雷达，40s 关，50s 开，80s 开着雷达被敌方远距炮兵击毁
      {
        id: 101, player: 1, unit: 12, kind: 'airDefense', name: 'Pantsir S1', cost: 250,
        born: 0, end: 80, death: 80,
        track: [0, 0, 0, 0, 80, 0, 0, 0],
        radar: [10, 1, 40, 0, 50, 1],
      },
      // 己方侦察：0..100s 在场，覆盖率 50%
      {
        id: 102, player: 1, unit: 68, kind: 'recon', name: 'Scout Snipers', cost: 80,
        born: 0, end: 100, death: 100,
        track: [0, 200, 0, 0, 100, 200, 0, 0],
      },
      // 敌方远程炮兵：远在 5000 wu 外（超出友方全部对地光学），在 80s 击毁 Pantsir -> 同时触发开雷达阵亡 & 视野盲区阵亡
      {
        id: 201, player: 2, unit: 11, kind: 'artillery', name: 'M142 HIMARS', cost: 300,
        born: 0, end: null, death: null,
        track: [0, 5000, 0, 0, 200, 5000, 0, 0],
      },
    ],
    missiles: [],
    shots: [],
    ammo: {},
    deaths: [[80, 201, 101]],
    control: [],
  });

  const audit = analyzeReplaySelfCoaching(scene, 1);
  assert.equal(audit.team, 'alpha');
  assert.equal(audit.hasRadarTelemetry, true);
  assert.equal(audit.radarSummary.platformCount, 1);
  // 10..40 (30s) + 50..80 (30s) = 60s / 80s = 75%
  assert.equal(audit.radarSummary.totalRadarOnSecs, 60);
  assert.equal(audit.radarSummary.dutyCyclePct, 75);
  assert.equal(audit.radarSummary.totalToggles, 3);
  assert.equal(audit.radarSummary.radarOnDeaths, 1);
  assert.equal(audit.radarOnDeathEvents[0].unitId, 101);
  assert.equal(audit.radarOnDeathEvents[0].radarOnStreakSecs, 30);

  // 5000 wu 外的 HIMARS 未被己方点亮 -> 记入视野盲区阵亡，且按 1 wu = 2 UI m 报 10000m（修复 0.5× 缩放 bug）
  assert.equal(audit.terrainMode, 'flat_approx');
  assert.equal(audit.visionSummary.totalFriendlyDeaths, 1);
  assert.equal(audit.visionSummary.visionGapDeaths, 1);
  assert.equal(audit.visionSummary.reconUptimePct, 50);
  assert.equal(audit.visionGapEvents[0].unitId, 101);
  assert.equal(audit.visionGapEvents[0].killerName, 'M142 HIMARS');
  assert.equal(audit.visionGapEvents[0].distanceM, 10000);
});

test('replay audit handles short-lived radar units (<15s) and launch-time spotted long-flight missiles', () => {
  const scene = prepareScene({
    format: 1,
    match: 999124,
    client: '1.3.0.1',
    map: null,
    mapName: 'ShortTest',
    duration: 100,
    winner: 'alpha',
    players: [
      { id: 1, name: 'Self', team: 'alpha' },
      { id: 2, name: 'Enemy', team: 'bravo' },
    ],
    hasRadarTelemetry: true,
    units: [
      // 存活仅 10 秒的防空车：togglesPerMin 必须为 null（不伪标“/分”）
      {
        id: 10, player: 1, unit: 12, kind: 'airDefense', name: 'Pantsir S1', cost: 250,
        born: 0, end: 10, death: 10,
        track: [0, 0, 0, 0, 10, 0, 0, 0],
        radar: [2, 1, 6, 0],
      },
      // 己方侦察在 100 wu 内：敌方在 t=20 发射导弹（被点亮），导弹飞 10 秒于 t=30 击毁友军（此时 6s 开火暴露已过），
      // 发射窗已被点亮，不应误判为视野盲区阵亡；但在 t=30 侦察已经不在现场（t=25 撤离）。
      {
        id: 11, player: 1, unit: 68, kind: 'recon', name: 'Scout Snipers', cost: 80,
        born: 0, end: 25, death: null,
        track: [0, 200, 0, 0, 25, 200, 0, 0],
      },
      {
        id: 12, player: 1, unit: 1, kind: 'ifv', name: 'BTR-82', cost: 80,
        born: 0, end: 30, death: 30,
        track: [0, 0, 0, 0, 30, 0, 0, 0],
      },
      {
        id: 20, player: 2, unit: 13, kind: 'tank', name: 'T-14 Armata', cost: 400,
        born: 0, end: null, death: null,
        // 距 BTR-82 1500 wu（超出 BTR-82 600 wu 视距），但距 t=20 仍在场的 Scout Snipers 仅 1300 wu（Scout 2400/2=1200 wu 开火惩罚后轻松点亮！）
        track: [0, 1500, 0, 0, 100, 1500, 0, 0],
      },
    ],
    missiles: [
      { id: 500, player: 2, ammo: 1, source: 20, target: 12, born: 20, end: 30, track: [20, 1500, 5, 0, 30, 0, 2, 0] },
    ],
    shots: [],
    ammo: {},
    deaths: [[30, 20, 12]],
    control: [],
  });

  const audit = analyzeReplaySelfCoaching(scene, 1);
  assert.equal(audit.radarSummary.togglesPerMin, null);
  assert.equal(audit.radarUnits[0].togglesPerMin, null);
  assert.equal(audit.visionSummary.visionGapDeaths, 0, '发射时被侦察点亮的长航时导弹不应误报为视野盲区阵亡');
});
