import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import ts from 'typescript';
const source = await readFile(new URL('../src/shared/battle-text.ts', import.meta.url), 'utf8');
const compiled = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } }).outputText;
const { alertText, clock, conquestNote, killNote, phaseLabel, phasePosture, tradeBudgetNote } = await import(`data:text/javascript;base64,${Buffer.from(compiled).toString('base64')}`);

const side = (extra = {}) => ({ conquest: 0, destroyed: 0, zones: 0, conquestStars: 0, conquestChange: null, conquestStarsAtEnd: 0, killStars: 0, ...extra });
const status = (extra = {}) => ({ phase: 1, phaseRemaining: 100, remaining: 1900, own: side(), enemy: side(),
  killLead: 0, killNeed: 1000, killSpare: 999, alertWindow: true, alerts: [], ...extra });

test('alert texts are the ones the player asked for, without 请', () => {
  assert.deepEqual(alertText, { getKills: '尽可能获得击杀', limitLosses: '控制战损', rushZone: '迅速踩点', holdZone: '守住点位' });
  for (const text of Object.values(alertText)) assert.ok(!text.includes('请'));
});

test('phases and clocks are written the way the game HUD writes them', () => {
  assert.deepEqual([1, 2, 3].map(phaseLabel), ['阶段 I', '阶段 II', '阶段 III']);
  assert.deepEqual([0, 5, 60, 372, 900].map(clock), ['0:00', '0:05', '1:00', '6:12', '15:00']);
});

test('the conquest note says when a star arrives or is lost', () => {
  assert.equal(conquestNote(side()), '');
  assert.equal(conquestNote(side({ conquest: 120, conquestChange: { secs: 80, stars: 1 } })), '1:20 后 +1');
  assert.equal(conquestNote(side({ conquest: 200, conquestStars: 1, conquestChange: { secs: 1, stars: 0 } })), '0:01 后 −1');
});

test('the kill note gives only the distance needed for the next star', () => {
  assert.equal(killNote(status({ killLead: 850, killNeed: 150, killSpare: 1849 })), '差 150 得星');
  // 对方已有一颗击杀星：追回去是打掉它的星。
  assert.equal(killNote(status({ killLead: -1100, killNeed: 101, killSpare: 899, enemy: side({ killStars: 1 }) })), '差 101 破星');
  assert.equal(killNote(status({ killLead: 4000, killNeed: null, killSpare: 1000 })), '');
});

test('trade budget note converts spare or deficit into intuitive unit exchange budget', () => {
  const spare = tradeBudgetNote(status({ own: side({ killStars: 1 }), killLead: 1280, killSpare: 280, killNeed: 720 }));
  assert.match(spare, /余量 280 分/);
  assert.match(spare, /主战\/重防空/);

  const deficit = tradeBudgetNote(status({ killLead: 820, killNeed: 180, killSpare: 819 }));
  assert.match(deficit, /得星需换 180 分/);
  assert.match(deficit, /步战\/炮车/);

  const breakStar = tradeBudgetNote(status({ enemy: side({ killStars: 1 }), killLead: -1090, killNeed: 91, killSpare: 909 }));
  assert.match(breakStar, /破星需换 91 分/);
});

test('phase posture tag fires only in final 120s window and matches star/alert state', () => {
  assert.equal(phasePosture(status({ alertWindow: false })), null);
  assert.deepEqual(
    phasePosture(status({ alertWindow: true, own: side({ conquestStarsAtEnd: 2, killStars: 1 }), enemy: side({ conquestStarsAtEnd: 1 }), killSpare: 220, alerts: ['limitLosses'] })),
    { label: '守分防掉星', tone: 'warn' },
  );
  assert.deepEqual(
    phasePosture(status({ alertWindow: true, own: side({ conquestStarsAtEnd: 2, killStars: 1 }), enemy: side({ conquestStarsAtEnd: 1 }), killSpare: 800, alerts: [] })),
    { label: '稳住勿送', tone: 'good' },
  );
  assert.deepEqual(
    phasePosture(status({ alertWindow: true, own: side({ conquestStarsAtEnd: 1 }), enemy: side({ conquestStarsAtEnd: 2, killStars: 1 }), alerts: ['rushZone'] })),
    { label: '强攻夺星', tone: 'bad' },
  );
  assert.deepEqual(
    phasePosture(status({ alertWindow: true, own: side({ conquestStarsAtEnd: 2 }), enemy: side({ conquestStarsAtEnd: 2 }), killNeed: 250, alerts: [] })),
    { label: '补点抢星', tone: 'warn' },
  );
});
