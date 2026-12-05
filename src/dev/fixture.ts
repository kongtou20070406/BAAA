// 预览用的虚构快照：一场进行中的 5v5，玩家状态覆盖各种情况。只在 dev/ 预览页里使用。

import type { EncounterRow } from "../shared/bindings/EncounterRow";
import type { HistoryRow } from "../shared/bindings/HistoryRow";
import type { MatchReportView } from "../shared/bindings/MatchReportView";
import type { PlayerReport } from "../shared/bindings/PlayerReport";
import type { PlayerDetail } from "../shared/bindings/PlayerDetail";
import type { PlayerHit } from "../shared/bindings/PlayerHit";
import type { PlayerView } from "../shared/bindings/PlayerView";
import type { RatingPoint } from "../shared/bindings/RatingPoint";
import type { Snapshot } from "../shared/bindings/Snapshot";
import type { Sortie } from "../shared/bindings/Sortie";
import type { UnitClass } from "../shared/bindings/UnitClass";

const now = Date.now();

function player(
  id: number,
  name: string | null,
  team: "alpha" | "bravo",
  rating: number | null,
  extra: Partial<PlayerView> = {},
): PlayerView {
  return {
    id,
    name,
    logName: name,
    traceCount: rating == null ? null : id === 102 ? 3 : 0,
    team,
    isSelf: false,
    profile:
      rating == null
        ? null
        : {
            name,
            level: 20 + (id % 70),
            rating,
            rank: 100 + id,
            ratingGames: 50 + (id % 400),
            ranked: {
              fights: 60 + (id % 400),
              wins: 30,
              losses: 28,
              leaves: id % 4,
              winRate: 0.42 + (id % 17) / 100,
              killLossRatio: 0.8 + (id % 9) / 10,
              costRatio: 0.9 + (id % 7) / 10,
              averageMinutes: 24 + (id % 11),
            },
            statsUpdatedAt: null,
            favoriteSpecs: [{ ids: [12], name: "俄罗斯国民近卫军", games: 14 }, { ids: [15], name: "机械化步兵", games: 10 }, { ids: [8], name: "近卫坦克旅", games: 4 }, { ids: [3], name: "美国海军陆战队", games: 2 }, { ids: [4], name: "装甲旅", games: 2 }],
            favoriteSpecPairs: [{ ids: [12, 15], name: "俄罗斯国民近卫军 + 机械化步兵", games: 10 }, { ids: [8, 12], name: "近卫坦克旅 + 俄罗斯国民近卫军", games: 4 }, { ids: [3, 4], name: "美国海军陆战队 + 装甲旅", games: 2 }],
            countrySpecs: {1: [{ids:[12],name:"俄罗斯国民近卫军",games:1},{ids:[15],name:"机械化步兵",games:1}]},
            lastSpecs: [{ ids: [12], name: "俄罗斯国民近卫军", games: 1 }, { ids: [15], name: "机械化步兵", games: 1 }],
            lastSpecMatch: 8999927, specSampleMatches: 18, specIdentifiedMatches: 16,
          },
    profileFetchedAt: rating == null ? null : now - 30_000,
    profileCurrent: rating != null,
    fetch: { state: "idle" },
    encounters: { total: 0, asTeammate: 0, asOpponent: 0, firstAt: null, lastAt: null },
    note: null,
    ...extra,
  };
}

const players: PlayerView[] = [
  player(101, "Ash", "alpha", 2143),
  player(102, "Birch_the_Longest_Name_In_Lobby", "alpha", 1987, {
    encounters: { total: 3, asTeammate: 0, asOpponent: 3, firstAt: now - 9e8, lastAt: now - 4e7 },
  }),
  player(103, null, "alpha", null, { fetch: { state: "fetching" } }),
  player(104, "Cedar", "alpha", 1720, { profileCurrent: false, profileFetchedAt: now - 86_400_000 * 3 }),
  player(105, "示例 なまえ", "alpha", 2310),
  player(201, "Dune", "bravo", 2055, {
    encounters: { total: 141, asTeammate: 138, asOpponent: 3, firstAt: now - 9e9, lastAt: now - 9e5 },
    note: "常一起排，喜欢直升机开局",
  }),
  player(202, "Starling", "bravo", 2201, { isSelf: true }),
  player(203, "Elm", "bravo", 1899, { fetch: { state: "failed", kind: "timeout", retryAt: now + 12_000 } }),
  player(204, "Fern", "bravo", 2002),
  player(205, "Grove", "bravo", null, { fetch: { state: "queued" } }),
];

function average(team: "alpha" | "bravo") {
  const rated = players.filter((p) => p.team === team && p.profile?.rating != null);
  const sum = rated.reduce((s, p) => s + (p.profile?.rating ?? 0), 0);
  return {
    team,
    players: players.filter((p) => p.team === team).length,
    rated: rated.length,
    averageRating: rated.length ? sum / rated.length : null,
  };
}

export const fixtureSnapshot: Snapshot = {
  replay: null,
  revision: 42,
  log: { searching: false, dir: "C:\\Games\\broken_arrow\\GameLogs", selectedFile: null, file: "Gamelog__2026_11_16__18_51.log", ready: true, error: null },
  persona: "Starling",
  gameVersion: "1.2.2.1",
  selfId: 202,
  api: { inFlight: 1, queued: 1, pausedUntil: null, lastError: null },
  reminders: [
    { id: 1, label: "第 10 分钟", atSecs: 600, enabled: true, fireAt: now - 401_000 + 600_000, outcome: null, outcomeAt: null },
    { id: 2, label: "第 15 分钟", atSecs: 900, enabled: true, fireAt: now - 401_000 + 900_000, outcome: null, outcomeAt: null },
  ],
  alert: { seq: 1, matchId: 9000001, ruleId: 1, label: "第 10 分钟", at: now - 2000 },
  ui: {},
  current: {
    mode: "unknown",
    labels: { 101: [{symbol:"疑", detail:[
      "仅统计多人对战（5v5）。",
      "出兵分超限：出兵分 − 退款分 × 80% 超过 1000 + 5 × 对局秒数。",
      "每场超限都伴随队友离场或同队移交。掉线可能提高队友收入，判定可能不准确。",
      "", "11/24 20:15  煤山  ·  对局 ID 9000101  ·  净出兵 8620.0 / 上限 8000 · 同队有单位移交，可能短暂掉线",
    ].join("\n")}], 103:[{symbol:"挂",detail:[
      "仅统计多人对战（5v5）。",
      "最近最多 15 场有效排位中，当前版本有 1 场单位冷却超限。单场超限即标「挂」。每场列出提前最多的一次出动。",
      "", "11/24 20:15  煤山  ·  对局 ID 9000101  ·  AAVP MICLIC · 最多 2 份 · 14:30 出动，最早 15:14 可用 · 至少提前 44 秒",
     ].join("\n")}], 201:[{symbol:"挂",detail:[
      "仅统计多人对战（5v5）。",
      "最近最多 15 场有效排位中，当前版本有 3 场单位冷却超限。单场超限即标「挂」。每场列出提前最多的一次出动。",
      "", "11/24 20:15  煤山  ·  对局 ID 9000101  ·  AAVP MICLIC · 最多 2 份 · 14:30 出动，最早 15:14 可用 · 至少提前 44 秒",
      "11/23 18:10  黑海岸  ·  对局 ID 9000102  ·  M142 HIMARS · 最多 2 份 · 20:30 出动，最早 22:00 可用 · 至少提前 90 秒",
      "11/22 12:40  煤山  ·  对局 ID 9000103  ·  Motostrelki · 最多 8 份 · 6:00 出动，最早 6:25 可用 · 至少提前 25 秒",
    ].join("\n")}], 102: [
      { symbol: "效", detail: [
        "至少 5 场排位，每场同时满足：",
        "① 派出至少 5 个单位。",
        "② 每单位平均击杀至少 0.8 个敌人，",
        "　 且达到同场其余九人平均值的 1.6 倍。",
        "",
        "11/24 20:15  煤山  ·  对局 ID 8999927  ·  本人 1.24 / 其余九人 0.62",
        "11/23 18:10  黑海岸  ·  对局 ID 8999853  ·  本人 1.20 / 其余九人 0.70",
        "11/22 12:40  煤山  ·  对局 ID 8999816  ·  本人 0.95 / 其余九人 0.56",
        "11/20 09:15  死亡中心  ·  对局 ID 8999779  ·  本人 1.43 / 其余九人 0.70",
        "11/18 13:00  煤山  ·  对局 ID 8999742  ·  本人 1.08 / 其余九人 0.61",
      ].join("\n") },
      { symbol: "车", detail: [
        "本局同队，且曾整组同队：",
        "2–4 人：至少 3 场",
        "5 人：至少 2 场",
        "",
        "疑似 2 人车队 · 整组同队 3 场",
        "• Birch_the_Longest_Name_In_Lobby",
        "• Ash",
        "",
        "11/24 20:15  煤山  ·  对局 ID 8999927",
        "11/23 18:10  黑海岸  ·  对局 ID 8999853",
        "11/22 12:40  煤山  ·  对局 ID 8999816",
      ].join("\n") },
    ] },
    matchId: 9000001,
    phase: "inBattle",
    connection: "connected",
    rejoined: false,
    map: "Central Village",
    scenario: "Central Village_network",
    deck: "my deck",
    clock: { startAt: now - 401_000, source: "logEstimate" },
    discoveredAt: now - 520_000,
    endedAt: null,
    selfTeam: "bravo",
    rosterKnown: true,
    connectingNames: [],
    pendingNames: {},
    inferredParties: [],
    inferredTeammates: [],
    players,
    teams: [average("alpha"), average("bravo")],
  },
  archive: { pending: 1, lastArchived: 8999963, seq: 3 },
};

/** 玩家档案：用快照里的玩家拼一份，加上虚构的历史与同场记录。 */
export function fixtureDetail(id: number): PlayerDetail | null {
  const p = players.find((x) => x.id === id);
  if (!p) return null;
  const day = 86_400_000;
  const history: RatingPoint[] = Array.from({ length: 14 }, (_, i) => ({
    at: now - (14 - i) * day,
    rating: (p.profile?.rating ?? 1800) - 120 + Math.round(Math.sin(i / 2) * 60 + i * 9),
    level: p.profile?.level ?? null,
    rank: null,
    ratingGames: null,
  }));
  const maps = ["Airport", "Central Village", "Suwalki", "Baltiisk", "Coast"];
  const matches: EncounterRow[] = Array.from({ length: Math.min(8, p.encounters.total || 3) }, (_, i) => ({
    matchId: 9000001 - (i + 1) * 37,
    at: now - (i + 1) * day * 0.7,
    map: maps[i % maps.length],
    relation: i % 3 === 2 ? "opponent" : "teammate",
    team: i % 2 ? "alpha" : "bravo",
    phase: "ended",
    logName: p.logName,
    durationMs: (18 + ((i * 7) % 25)) * 60_000,
  }));
  return {
    id: p.id,
    name: p.name,
    logName: p.logName,
    steamId: `76561190000000${String(p.id).padStart(3, "0")}`,
    traceCount: p.traceCount,
    traceCheckedAt: p.traceCount == null ? null : now - 30_000,
    profile: p.profile,
    fetchedAt: p.profileFetchedAt,
    firstSeenAt: now - 120 * day,
    lastSeenAt: now - 600_000,
    note: p.note ? { body: p.note, updatedAt: now - 3 * day } : null,
    encounters: p.encounters,
    coPlayers: players.filter(other => other.id !== id).map((other, i) => ({
      id: other.id, name: other.name, games: Math.max(2, 8 - i),
    })),
    history,
    matches,
    isSelf: p.isSelf,
    isFavorite: localStorage.getItem(`bax.dev.favorite.${id}`) === "1",
  };
}

export function fixtureHits(query: string): PlayerHit[] {
  const q = query.trim().toLowerCase();
  return players
    .filter((p) => !q || String(p.id) === q || (p.name ?? "").toLowerCase().includes(q))
    .map((p) => ({
      id: p.id,
      name: p.name,
      logName: p.logName,
      rating: p.profile?.rating ?? null,
      level: p.profile?.level ?? null,
      traceCount: p.traceCount,
      observedWarnings: fixtureSnapshot.current?.labels[p.id]?.map(tag => tag.symbol)
        .filter(symbol => ["挂", "疑", "远", "效", "空"].includes(symbol)).join("、") || null,
      lastSeenAt: now - 600_000,
      encounters: p.encounters.total,
      hasNote: p.note != null,
      isFavorite: localStorage.getItem(`bax.dev.favorite.${p.id}`) === "1",
    }));
}
// ------------------------------------------------------------ 比赛记录与战后分析

// 最后一个是虚构的长地图名，用来检查比赛记录列表的省略
const maps = ["Airport", "Central Village", "Suwalki", "Baltiisk", "Coast", "Northern Industrial Harbor District"];

export const fixtureMatches: HistoryRow[] = Array.from({ length: 13 }, (_, i) => {
  const matchId = 9000001 - i * 37;
  const report: HistoryRow["report"] =
    i === 0
      ? { state: "none" }
      : i === 1
        ? { state: "pending", attempts: 2, nextAt: now + 240_000 }
        : i === 3
          ? { state: "cancelled" }
          : i === 5
          ? { state: "gaveUp", attempts: 13, lastError: "站点没有收录这条数据" }
          : { state: "ready", fetchedAt: now - i * 3_600_000 };
  return {
    matchId,
    at: now - i * 3_000_000 - 520_000,
    map: maps[i % maps.length],
    phase: i === 0 ? "inBattle" : "ended",
    selfTeam: i === 2 ? "spectators" : "bravo",
    won: report.state === "ready" && i !== 2 && i !== 4 ? i % 3 !== 1 : null,
    isDraw: i === 4,
    players: 10,
    durationMs: i === 0 ? null : report.state === "cancelled" ? 49 : (19 + ((i * 7) % 20)) * 60_000 + 13_000,
    report,
  };
});

// 最后一场只有 STB 战报，本机日志未记录。
export const fixtureHistory = fixtureMatches.slice(0, -1);

/** 固定种子的伪随机数，预览每次一样。 */
function seeded(seed: number) {
  let x = seed;
  return () => {
    x = (x * 1103515245 + 12345) % 2147483648;
    return x / 2147483648;
  };
}

const fixtureUnits: { id: number; name: string; cls: UnitClass; cost: number }[] = [
  { id: 191, name: "M1A2 SEP v3", cls: "tank", cost: 260 },
  { id: 15, name: "M2A2 Bradley", cls: "ifv", cost: 140 },
  { id: 59, name: "Marines", cls: "infantry", cost: 45 },
  { id: 4, name: "侦察车 D", cls: "recon", cost: 70 },
  { id: 11, name: "M142 HIMARS", cls: "artillery", cost: 210 },
  { id: 10, name: "AN/TWQ-1 Avenger", cls: "airDefense", cost: 150 },
  { id: 8, name: "AH-64D Longbow", cls: "helicopter", cost: 230 },
  { id: 169, name: "Su-35S", cls: "jet", cost: 290 },
  { id: 242, name: "HEMTT", cls: "supply", cost: 40 },
  { id: 900010, name: "运输车 J", cls: "transport", cost: 30 },
];

export function fixtureReport(id: number): MatchReportView | null {
  const row = fixtureMatches.find((r) => r.matchId === id);
  if (!row || row.report.state !== "ready") return null;
  const rand = seeded(id);
  const minutes = Math.ceil((row.durationMs ?? 1_500_000) / 60_000);
  const durationSecs = Math.floor((row.durationMs ?? 1_500_000) / 1000);
  const won = row.won ?? false;
  const sorties: Sortie[] = [];
  const reports: PlayerReport[] = players.map((p, index) => {
    const own: Sortie[] = [];
    const total = 18 + Math.floor(rand() * 30);
    for (let k = 0; k < total; k++) {
      const u = fixtureUnits[Math.floor(rand() * fixtureUnits.length)];
      const spawnSecs = k < 6 ? 0 : Math.floor(rand() * durationSecs);
      const dies = rand() < 0.55;
      const endSecs = dies ? Math.min(durationSecs, spawnSecs + Math.floor(rand() * 600)) : null;
      const cost = Math.round(u.cost * (1.1 + rand() * 0.4));
      const refunded = u.cls === "jet" && rand() < 0.4;
      const kills = dies ? Math.floor(rand() * 3) : Math.floor(rand() * 6);
      own.push({
        player: p.id,
        unitId: u.id,
        variantKey: String(u.id), unitName: u.name, thumbnail: null,
        class: u.cls,
        spawnSecs,
        deathSecs: refunded ? null : endSecs,
        refundSecs: refunded ? endSecs : null,
        // AH-64D 示例挂载 347 + 348。
        configuration: u.id === 8 ? ["外侧挂架 · 8x 地狱火-L", "内侧挂架 · 38x 九头蛇"] : [],
        loadout: u.id === 8 ? { points: 250, deathCooldownSecs: 735 } : null,
        cost,
        refunded,
        airdropped: k % 9 === 0,
        transferredTo: index === 3 && k === 7 ? players[2].id : null,
        kills, damage: kills * 180 + 40,
        metrics: { buildings: 0, damageReceived: refunded || endSecs == null ? 8 : 150, friendlyDamageDealt: 0,
          friendlyDamageReceived: 0, selfDamage: 0, selfDestroyed: 0, supply: u.id % 31 + 7, airdropped: Number(k % 9 === 0) },
      });
    }
    sorties.push(...own);
    const valueByMinute = Array.from({ length: minutes }, () => 0);
    const comp = new Map<UnitClass, { count: number; value: number; damage: number; lossValue: number }>();
    const units = new Map<number, PlayerReport["units"][number]>();
    for (const s of own) {
      const v = s.refunded ? 0 : s.cost;
      if (!s.refunded || s.refundSecs != null) {
        valueByMinute[Math.min(minutes - 1, Math.floor(s.spawnSecs / 60))] += s.cost;
        if (s.refundSecs != null) valueByMinute[Math.min(minutes - 1, Math.floor(s.refundSecs / 60))] -= s.cost;
      }
      const c = comp.get(s.class) ?? { count: 0, value: 0, damage: 0, lossValue: 0 };
      c.count++;
      c.value += s.cost;
      c.damage += s.damage;
      if (s.deathSecs != null && !s.refunded) c.lossValue += s.cost;
      comp.set(s.class, c);
      const r: PlayerReport["units"][number] = units.get(s.unitId) ?? {
        scoredDeployments: [],
        unitId: s.unitId,
        variantKey: s.variantKey, unitName: s.unitName, thumbnail: s.thumbnail,
        class: s.class,
        count: 0,
        refunded: 0,
        dead: 0,
        kills: 0,
        damage: 0,
        value: 0,
        metrics: { buildings:0, damageReceived:0, friendlyDamageDealt:0, friendlyDamageReceived:0, selfDamage:0, selfDestroyed:0, supply:0, airdropped:0 },
        transferred:0, lastSpawnSecs:s.spawnSecs, deployedScore:0, lossValue:0,
        firstSpawnSecs: s.spawnSecs,
      };
      r.count++;
      r.scoredDeployments.push({ cost: s.cost, refunded: s.refunded, destructionScore: s.kills * (45 + (s.unitId * 7 + s.spawnSecs) % 52 * 5) });
      r.deployedScore += s.cost;
      if (!s.refunded && s.deathSecs != null) r.lossValue += s.cost;
      r.metrics.supply += s.unitId%31+7;
      r.metrics.damageReceived += s.deathSecs == null ? 8 : 150;
      r.metrics.airdropped += Number(s.airdropped);
      r.transferred += Number(s.transferredTo != null);
      r.lastSpawnSecs = Math.max(r.lastSpawnSecs ?? s.spawnSecs, s.spawnSecs);
      r.refunded += s.refunded ? 1 : 0;
      r.dead += s.deathSecs != null ? 1 : 0;
      r.kills += s.kills;
      r.damage += s.damage;
      r.value += v;
      r.firstSpawnSecs = Math.min(r.firstSpawnSecs ?? s.spawnSecs, s.spawnSecs);
      units.set(s.unitId, r);
    }
    const deployed = valueByMinute.reduce((a, b) => a + b, 0);
    const old = p.profile?.rating ?? null;
    const playerWon = (p.team === "bravo") === won;
    return {
      id: p.id,
      name: p.name,
      team: p.team,
      oldRating: old,
      newRating: old == null ? null : old + (playerWon ? 9 + Math.round(rand() * 8) : -(8 + Math.round(rand() * 8))),
      deployedValue: deployed,
      destructionScore: [...units.values()].reduce((sum, u) => sum + u.scoredDeployments.reduce((n, s) => n + s.destructionScore, 0), 0),
      lossesScore: Math.round(deployed * (0.4 + rand() * 0.5)),
      destruction: Math.floor(10 + rand() * 40),
      losses: Math.floor(8 + rand() * 30),
      damageDealt: Math.round(rand() * 40000),
      damageReceived: Math.round(rand() * 30000),
      objectives: Math.floor(rand() * 6),
      supplyConsumed: [...units.values()].reduce((n,u) => n+u.count*(u.unitId%31+7),0),
      supplyFromAllies: Math.floor(rand() * 500),
      supplyByAllies: Math.floor(rand() * 500),
      supplyCaptured: Math.floor(rand() * 400),
      supplyAirdropped: null,
      deserter: p.id === 103,
      sorties: own.length,
      refunded: own.filter((s) => s.refunded).length,
      dead: own.filter((s) => s.deathSecs != null).length,
      transferredOut: own.filter((s) => s.transferredTo != null).length,
      lastSpawnSecs: Math.max(...own.map((s) => s.spawnSecs)),
      valueByMinute,
      composition: [...comp.entries()].map(([cls, c]) => ({ class: cls, ...c })).sort((a, b) => b.value - a.value),
      units: [...units.values()].sort((a, b) => b.value - a.value),
    };
  });
  sorties.sort((a, b) => a.spawnSecs - b.spawnSecs);
  const team = (t: "alpha" | "bravo") => {
    const ps = reports.filter((p) => p.team === t);
    const sum = (f: (p: PlayerReport) => number | null) => ps.reduce((a, p) => a + (f(p) ?? 0), 0);
    const ratings = ps.map((p) => p.oldRating).filter((r): r is number => r != null);
    return {
      team: t,
      players: ps.length,
      won: row.isDraw ? null : (t === "bravo") === won,
      points: t === "bravo" ? (won ? 2000 : 1340) : won ? 1410 : 2000,
      avgRating: ratings.length ? ratings.reduce((a, b) => a + b, 0) / ratings.length : null,
      deployedValue: sum((p) => p.deployedValue),
      destructionScore: sum((p) => p.destructionScore),
      lossesScore: sum((p) => p.lossesScore),
      destruction: sum((p) => p.destruction),
      losses: sum((p) => p.losses),
      objectives: sum((p) => p.objectives),
      supplyConsumed: sum((p) => p.supplyConsumed),
      valueByMinute: Array.from({ length: minutes }, (_, i) => ps.reduce((a, p) => a + p.valueByMinute[i], 0)),
    };
  };
  return {
    supply: reports.map(p => ({
      id:p.id, name:p.name ?? String(p.id), team:p.team!, consumed:p.supplyConsumed ?? 0,
      fromAllies:p.supplyFromAllies ?? 0, byAllies:p.supplyByAllies ?? 0,
      models:p.units.map(u => ({id:u.unitId, name:u.unitName, class:u.class, thumbnail:u.thumbnail, points:u.metrics.supply,
        activity:{count:u.count, dead:u.dead, refunded:u.refunded, kills:u.kills, damage:u.damage, metrics:u.metrics}})),
    })),
    analysis: {
      matchId: id,
      startTime: row.at + 90_000,
      durationSecs: Math.round((row.durationMs ?? 0) / 1000),
      mapId: 3,
      winner: row.isDraw ? null : won ? "bravo" : "alpha",
      alphaPoints: won ? 1410 : 2000,
      bravoPoints: won ? 2000 : 1340,
      minutes,
      estimatedUnitCount: 0, catalogComplete: true,
      teams: [team("alpha"), team("bravo")],
      players: reports,
      sorties,
      unitNames: Object.fromEntries(fixtureUnits.map((u) => [u.id, u.name])),
    },
    matchId: id,
    mode: "ranked",
    isDraw: row.isDraw,
    spectators: [],
    aiPlayers: [0, 0],
    specs: Object.fromEntries(players.map(p => [p.id, [{ ids: [5], name: "空降部队", games: 1 }, { ids: [6], name: "海军陆战队", games: 1 }]])),
    map: row.map,
    selfId: row.selfTeam === "spectators" ? null : fixtureSnapshot.selfId,
    selfTeam: row.selfTeam,
    fetchedAt: now - 3_600_000,
    catalogFetchedAt: now - 86_400_000,
  };
}
