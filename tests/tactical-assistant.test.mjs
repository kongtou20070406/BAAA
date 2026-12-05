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

const {
  buildMapBrief,
  EDGE_ETA_DISCLAIMER,
  formatEta,
  matchMapIndexEntry,
  TERRAIN_CLASS,
} = await vite.ssrLoadModule('/src/shared/map-brief.ts');
const {
  ADJUTANT_MIN_COOLDOWN_MS,
  AdjutantEngine,
  shouldAutoCollapseOpenerDrawer,
} = await vite.ssrLoadModule('/src/shared/adjutant.ts');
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

test('map-brief computes 3 tactical anchors per objective, miniMap grid, and road+forest AA priority on flat maps', async () => {
  const mapJson = JSON.parse(await readFile(new URL('../public/replay-maps/baltiisk/map.json', import.meta.url), 'utf8'));
  const binBuf = await readFile(new URL('../public/replay-maps/baltiisk/terrain-heights.bin', import.meta.url));
  const rawHeights = new Int16Array(binBuf.buffer, binBuf.byteOffset, binBuf.byteLength / 2);

  // 合成一张覆盖全图的地物网格：平地为主，沿主要干道放道路+林缘，验证三类锚点与缩略图网格
  const W = 300;
  const H = 300;
  const pixels = new Uint8Array(W * H).fill(TERRAIN_CLASS.open);
  for (let r = 0; r < H; r++) {
    for (let c = 0; c < W; c++) {
      if (r % 25 === 0 || c % 25 === 0) pixels[r * W + c] = TERRAIN_CLASS.road;
      else if ((r % 25 <= 4 || c % 25 <= 4) && (r + c) % 3 === 0) pixels[r * W + c] = TERRAIN_CLASS.forest;
    }
  }
  const coverGrid = {
    pixels,
    width: W,
    height: H,
    sceneToPixel: [W / 9000, 0, H / 9000, H],
  };

  const brief = buildMapBrief(mapJson, rawHeights, coverGrid);
  assert.equal(brief.hasCoverData, true);
  assert.equal(brief.miniMap.cols, 88);
  assert.equal(brief.miniMap.rows, 88);
  assert.equal(brief.miniMap.elevNorm.length, 88 * 88);
  assert.equal(brief.miniMap.cover.length, 88 * 88);
  assert.ok(brief.anchors.length >= brief.objectives.length * 3, '每个排位点位应产出 ①侦察 / ②防空补给 / ③路网伏击 三类锚点');

  for (const obj of brief.objectives) {
    assert.ok(obj.outlineNorm.length >= 3);
    const kinds = new Set(obj.anchors.map(a => a.kind));
    assert.ok(kinds.has('recon'));
    assert.ok(kinds.has('sam_supply'));
    assert.ok(kinds.has('ambush'));
    for (const a of obj.anchors) {
      assert.ok(a.nx >= 0 && a.nx <= 1);
      assert.ok(a.nz >= 0 && a.nz <= 1);
      assert.ok(a.rationale.length > 6);
    }
  }

  // 平坦图验证：防空/补给锚点优先选择贴路+林缘位，而非无道路孤立区域
  const flatMap = {
    scene: 'FlatTest',
    size: [4000, 4000],
    bounds: { xmin: 0, xmax: 4000, zmin: -4000, zmax: 0 },
    objectives: [
      { uid: 1, name: 'Alpha', outline: [[1900, -2100], [2100, -2100], [2100, -1900], [1900, -1900]] },
    ],
    layouts: { matchmaking: [1] },
  };
  const fw = 200;
  const fh = 200;
  const flatPixels = new Uint8Array(fw * fh).fill(TERRAIN_CLASS.open);
  // 仅在东侧 x ≈ 2600（距点 ~600 wu）铺设道路+林带
  for (let r = 60; r < 140; r++) {
    for (let c = 128; c <= 134; c++) flatPixels[r * fw + c] = TERRAIN_CLASS.road;
    for (let c = 122; c < 128; c++) flatPixels[r * fw + c] = TERRAIN_CLASS.forest;
  }
  const flatBrief = buildMapBrief(flatMap, null, {
    pixels: flatPixels,
    width: fw,
    height: fh,
    sceneToPixel: [fw / 4000, 0, fh / 4000, fh],
  });
  const samAnchor = flatBrief.anchors.find(a => a.kind === 'sam_supply');
  assert.ok(samAnchor);
  assert.match(samAnchor.coverTag, /贴路/);
});

test('L1 Battlefield Adjutant enforces priority, cooldown, aircraft-loss exclusion, and silence on stale HUD', () => {
  const mkBattle = (over = {}) => ({
    phase: 1,
    remaining: 1800,
    phaseRemaining: 300,
    own: { conquest: 100, conquestRate: 1, conquestStars: 1, conquestStarsAtEnd: 1, conquestChange: null, destroyed: 200, killStars: 0 },
    enemy: { conquest: 100, conquestRate: 1, conquestStars: 1, conquestStarsAtEnd: 1, conquestChange: null, destroyed: 200, killStars: 0 },
    killLead: 0,
    killNeed: 150,
    killSpare: null,
    alertWindow: false,
    alerts: [],
    staleSecs: 0,
    ...over,
  });

  const engine = new AdjutantEngine();
  const t0 = 500_000;

  // 关闭开关或 HUD 遮挡推算（staleSecs > 0）必须严格静默
  assert.equal(engine.evaluate({ nowMs: t0, enabled: false, matchPhase: 'inBattle', battle: mkBattle({ alertWindow: true, phaseRemaining: 90 }), air: null }, 'm1'), null);
  assert.equal(engine.evaluate({ nowMs: t0, enabled: true, matchPhase: 'inBattle', battle: mkBattle({ alertWindow: true, phaseRemaining: 90, staleSecs: 4 }), air: null }, 'm1'), null);

  // 已在返航的低油量战机不误报；未返航且油量 < 25% 最高优先级抢占终局姿态提醒
  const airReturning = {
    gameVersion: '1.3.0',
    deck: null,
    own: [],
    airborneUnits: [{ cardKey: 'own:0', unitId: 169, name: 'Su-35S', hpPct: 90, fuelPct: 18, returning: true }],
    namesKnown: true,
    enemy: { country: null, intelReports: 0, spotted: 0, nukeSuspects: [], threats: [], players: [], timers: [] },
  };
  const postureOnly = engine.evaluate(
    { nowMs: t0, enabled: true, matchPhase: 'inBattle', battle: mkBattle({ alertWindow: true, phaseRemaining: 90, alerts: ['limitLosses'] }), air: airReturning },
    'm1',
  );
  assert.equal(postureOnly?.category, 'phase_posture');

  const airCritical = {
    ...airReturning,
    airborneUnits: [{ cardKey: 'own:0', unitId: 169, name: 'Su-35S', hpPct: 90, fuelPct: 19, returning: false }],
  };
  const urgentFuel = engine.evaluate(
    { nowMs: t0 + 1_000, enabled: true, matchPhase: 'inBattle', battle: mkBattle({ alertWindow: true, phaseRemaining: 89 }), air: airCritical },
    'm1',
  );
  assert.equal(urgentFuel?.category, 'low_fuel');
  assert.equal(urgentFuel?.tone, 'urgent');
  assert.match(urgentFuel.text, /19%/);

  // 25 秒冷却期内不重复刷屏低油量提醒
  const afterExpire = engine.evaluate(
    { nowMs: t0 + 12_000, enabled: true, matchPhase: 'inBattle', battle: mkBattle({ phaseRemaining: 78 }), air: airCritical },
    'm1',
  );
  assert.equal(afterExpire, null);
  const afterCooldown = engine.evaluate(
    { nowMs: t0 + 1_000 + ADJUTANT_MIN_COOLDOWN_MS, enabled: true, matchPhase: 'inBattle', battle: mkBattle({ phaseRemaining: 60 }), air: airCritical },
    'm1',
  );
  assert.equal(afterCooldown?.category, 'low_fuel');

  // 10 秒滑窗突损 >= 220 排除已追踪的己方战机被击落（350 分），不误报地面侧翼突损
  const e2 = new AdjutantEngine();
  e2.evaluate({ nowMs: t0, enabled: true, matchPhase: 'inBattle', battle: mkBattle({ enemy: { ...mkBattle().enemy, destroyed: 400 } }), air: null }, 'm2');
  const planeLostAir = {
    gameVersion: '1.3.0',
    deck: null,
    own: [{
      key: 'own:0', unitId: 169, name: 'Su-35S', country: 'Russia', cost: 350, unscathed: 60, outOfAmmo: 120, destroyed: 300, nuke: false, options: [], copies: 1, airborne: 0,
      timers: [{ reason: 'destroyed', lostHp: 0, startedAt: t0 + 3_000, readyAt: t0 + 303_000, calibrated: true }],
    }],
    airborneUnits: [],
    namesKnown: true,
    enemy: { country: null, intelReports: 0, spotted: 0, nukeSuspects: [], threats: [], players: [], timers: [] },
  };
  const suppressedByPlane = e2.evaluate(
    { nowMs: t0 + 4_000, enabled: true, matchPhase: 'inBattle', battle: mkBattle({ enemy: { ...mkBattle().enemy, destroyed: 750 } }), air: planeLostAir },
    'm2',
  );
  assert.equal(suppressedByPlane, null, '已被追踪的己方 350 分战机击落不应误报地面侧翼突损');

  const groundSpike = e2.evaluate(
    { nowMs: t0 + 6_000, enabled: true, matchPhase: 'inBattle', battle: mkBattle({ enemy: { ...mkBattle().enemy, destroyed: 1050 } }), air: planeLostAir },
    'm2',
  );
  assert.equal(groundSpike?.category, 'loss_spike');
  assert.match(groundSpike.text, /300 分/);

  assert.equal(shouldAutoCollapseOpenerDrawer('deployment', 'inBattle', 'threat-deck'), true);
  assert.equal(shouldAutoCollapseOpenerDrawer('inBattle', 'inBattle', 'threat-deck'), false);
});

test('replay audit builds 30s efficiency timeline, pinpoints worst 3-min window and first heavy loss (>=200)', () => {
  const scene = prepareScene({
    format: 1,
    match: 999125,
    client: '1.3.0.1',
    map: null,
    mapName: 'TimelineArena',
    duration: 420,
    winner: 'bravo',
    players: [
      { id: 1, name: 'Self', team: 'alpha' },
      { id: 2, name: 'Enemy', team: 'bravo' },
    ],
    hasRadarTelemetry: false,
    units: [
      // t=20 损失 80 分轻步兵（不算重损）
      { id: 1, player: 1, unit: 57, kind: 'infantry', name: 'Mech. Riflemen', cost: 80, born: 0, end: 20, death: 20, track: [0, 0, 0, 0, 20, 0, 0, 0] },
      // t=190 首次重损：380 分 T-14；t=230 再损 250 分 Pantsir -> 最亏 3 分钟落在包含 180..360s 窗口
      { id: 2, player: 1, unit: 13, kind: 'tank', name: 'T-14 Armata', cost: 380, born: 0, end: 190, death: 190, track: [0, 0, 0, 0, 190, 0, 0, 0] },
      { id: 3, player: 1, unit: 12, kind: 'airDefense', name: 'Pantsir S1', cost: 250, born: 0, end: 230, death: 230, track: [0, 0, 0, 0, 230, 0, 0, 0] },
      // 敌方单位：t=40 被我击毁 180 分（前期净赚），主力存活
      { id: 20, player: 2, unit: 15, kind: 'ifv', name: 'M2A2 Bradley', cost: 180, born: 0, end: 40, death: 40, track: [0, 100, 0, 0, 40, 100, 0, 0] },
      { id: 21, player: 2, unit: 11, kind: 'artillery', name: 'M142 HIMARS', cost: 300, born: 0, end: null, death: null, track: [0, 2000, 0, 0, 420, 2000, 0, 0] },
    ],
    missiles: [],
    shots: [],
    ammo: {},
    deaths: [
      [20, 21, 1],
      [40, 2, 20],
      [190, 21, 2],
      [230, 21, 3],
    ],
    control: [],
  });

  const audit = analyzeReplaySelfCoaching(scene, 1);
  assert.equal(audit.efficiencyTimeline.length, 14); // 420 / 30 = 14 桶
  assert.equal(audit.efficiencyTimeline[0].lossValue, 80);
  assert.equal(audit.efficiencyTimeline[1].killValue, 180);

  assert.ok(audit.firstHeavyLoss);
  assert.equal(audit.firstHeavyLoss.unitId, 2);
  assert.equal(audit.firstHeavyLoss.unitName, 'T-14 Armata');
  assert.equal(audit.firstHeavyLoss.cost, 380);
  assert.equal(audit.firstHeavyLoss.t, 190);

  assert.ok(audit.worstThreeMinWindow);
  assert.equal(audit.worstThreeMinWindow.lossValue, 630);
  assert.equal(audit.worstThreeMinWindow.netValue, -630);
  assert.equal(audit.worstThreeMinWindow.topLossUnitId, 2);
  assert.equal(audit.worstThreeMinWindow.topLossT, 190);
});
