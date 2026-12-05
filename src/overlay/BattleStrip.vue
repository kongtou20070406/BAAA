<script setup lang="ts">
// 对局进行中的战况面板。
// `compact` 模式按 622×115 逻辑像素（2560×1600@150% DPI 下完整覆盖 932×172 原版顶部计分栏）设计：
// - 严格居中对称三栏：中央锚定大号阶段倒计时 + 双方总星数 + 击杀差，左右镜像呈现占点分段进度条与击杀值；
// - 底部独立点位带用青色方块与红色菱形呼应游戏原生视觉语言；
// - 阶段末尾红字闪烁与己方战机就绪浮字仍在面板下方完全透明区渲染（见 OverlayApp.vue）。
import { computed } from "vue";

import AnimatedNumber from "../shared/AnimatedNumber.vue";
import type { BattleSide, BattleStatus } from "../shared/battle";
import { clock, conquestNote, killNote, phaseLabel, phasePosture, tradeBudgetNote } from "../shared/battle-text";

const props = defineProps<{
  status: BattleStatus;
  animations: boolean;
  compact?: boolean;
  draggable?: boolean;
}>();

const drag = computed(() => (props.draggable ? "" : undefined));
const ownNote = computed(() => conquestNote(props.status.own));
const enemyNote = computed(() => conquestNote(props.status.enemy));
const kNote = computed(() => killNote(props.status));
const budgetNote = computed(() => tradeBudgetNote(props.status));
const posture = computed(() => phasePosture(props.status));
const ownStarsTotal = computed(() => props.status.own.conquestStarsAtEnd + props.status.own.killStars);
const enemyStarsTotal = computed(() => props.status.enemy.conquestStarsAtEnd + props.status.enemy.killStars);

function stars(count: number) { return "★".repeat(count); }

/** 三段式占点进度条：每 200 分一段（对应 1 颗占点星），返回第 idx 段（0..2）的填充比例 0..100%。 */
function conquestSegFill(score: number, idx: number): number {
  const start = idx * 200;
  return Math.max(0, Math.min(100, ((score - start) / 200) * 100));
}

/** 占点星变化方向：>0 涨星，<0 掉星，0 不变。 */
function conquestDelta(side: BattleSide): number {
  if (!side.conquestChange) return 0;
  return side.conquestChange.stars - side.conquestStars;
}

/** 三阶段进度条：第 idx 阶段（1..3）的已过进度 0..100%。 */
function phaseSegFill(idx: number): number {
  if (idx < props.status.phase) return 100;
  if (idx > props.status.phase) return 0;
  const elapsed = Math.max(0, Math.min(900, 900 - props.status.phaseRemaining));
  return (elapsed / 900) * 100;
}
</script>

<template>
  <section class="battle" :class="{ compact, closing: status.alertWindow, stale: status.staleSecs > 0 }" :data-tauri-drag-region="drag">
    <template v-if="compact">
      <!-- 顶部微信息行：严格居中，右上角自然留给悬浮窗工具按钮，不挤偏中央计时 -->
      <div class="hud-meta" :data-tauri-drag-region="drag">
        <div class="meta-left" :data-tauri-drag-region="drag">
          <span class="side-dot mine" />
          <span class="side-label mine">己方</span>
          <span v-if="status.staleSecs > 0" class="stale-pill" title="原版计分栏被单位卡片遮挡，按规则推算">推算</span>
          <span v-if="posture" class="posture-pill" :class="posture.tone" title="阶段最后 120 秒星差姿态建议">{{ posture.label }}</span>
        </div>
        <div class="meta-center" :data-tauri-drag-region="drag">
          <span class="phase-tag">{{ phaseLabel(status.phase) }}</span>
          <span class="meta-sep">·</span>
          <span class="total-time num" title="整场剩余时间">总 {{ clock(status.remaining) }}</span>
        </div>
        <div class="meta-right" :data-tauri-drag-region="drag" />
      </div>

      <!-- 核心三栏计分板：严格 1fr : 186px : 1fr 镜像对称 -->
      <div class="hud-board" :data-tauri-drag-region="drag">
        <!-- 左翼：己方 -->
        <div class="wing mine" :data-tauri-drag-region="drag">
          <div class="metric-block" :data-tauri-drag-region="drag" title="己方占点分（每 200 分一颗星，共三段）与下次星数变化时间">
            <div class="metric-head">
              <span class="m-left">
                <span class="m-label">占点</span>
                <span
                  v-if="ownNote"
                  class="eta-pill num"
                  :class="{ good: conquestDelta(status.own) > 0, bad: conquestDelta(status.own) < 0 }"
                >{{ ownNote }}</span>
              </span>
              <span class="m-val-wrap">
                <AnimatedNumber class="m-val num" :value="status.own.conquest" :enabled="animations" />
                <span v-if="status.own.conquestStars" class="star-pips">{{ stars(status.own.conquestStars) }}</span>
              </span>
            </div>
            <div class="seg-bar">
              <span v-for="i in 3" :key="'oc'+i" class="seg-track">
                <i class="seg-fill mine" :class="{ full: conquestSegFill(status.own.conquest, i - 1) >= 100 }" :style="{ width: `${conquestSegFill(status.own.conquest, i - 1)}%` }" />
              </span>
            </div>
          </div>

          <div class="kill-row" :data-tauri-drag-region="drag" title="己方本阶段摧毁敌方单位总分值">
            <span class="m-left">
              <span class="m-label">击杀</span>
              <span v-if="status.own.killStars" class="star-pips">{{ stars(status.own.killStars) }}</span>
            </span>
            <AnimatedNumber class="k-val mine num" :value="status.own.destroyed" :enabled="animations" />
          </div>
        </div>

        <!-- 中央视觉锚点：阶段总星数 + 大号倒计时 + 三阶段条 + 击杀差 -->
        <div class="center-core" :data-tauri-drag-region="drag">
          <div class="score-clock-row" :data-tauri-drag-region="drag">
            <span class="total-star mine num" title="己方本阶段预计总星数（维持当前点位至阶段结束的占点星 + 当前击杀星）">★{{ ownStarsTotal }}</span>
            <span class="hero-clock num" :class="{ closing: status.alertWindow }" title="本阶段剩余时间">{{ clock(status.phaseRemaining) }}</span>
            <span class="total-star enemy num" title="敌方本阶段预计总星数（维持当前点位至阶段结束的占点星 + 当前击杀星）">{{ enemyStarsTotal }}★</span>
          </div>

          <div class="phase-bar" :title="`${phaseLabel(status.phase)} 进度`">
            <span v-for="p in 3" :key="'ph'+p" class="phase-seg">
              <i class="phase-fill" :class="{ done: p < status.phase, active: p === status.phase, closing: p === status.phase && status.alertWindow }" :style="{ width: `${phaseSegFill(p)}%` }" />
            </span>
          </div>

          <div class="lead-pill" :data-tauri-drag-region="drag" :title="budgetNote ? `本阶段双方击杀值之差，每领先 1000 得一颗击杀星\n${budgetNote}` : '本阶段双方击杀值之差，每领先 1000 得一颗击杀星'">
            <span class="lead-k">击杀差</span>
            <AnimatedNumber class="lead-v num" :class="{ gain: status.killLead > 0, loss: status.killLead < 0 }" :value="status.killLead" signed :enabled="animations" />
            <span v-if="kNote" class="lead-need num">{{ kNote }}</span>
          </div>
        </div>

        <!-- 右翼：敌方（与左翼完全水平镜像，数字靠内便于眼动对比） -->
        <div class="wing enemy" :data-tauri-drag-region="drag">
          <div class="metric-block" :data-tauri-drag-region="drag" title="敌方占点分（每 200 分一颗星，共三段）与下次星数变化时间">
            <div class="metric-head">
              <span class="m-val-wrap">
                <span v-if="status.enemy.conquestStars" class="star-pips">{{ stars(status.enemy.conquestStars) }}</span>
                <AnimatedNumber class="m-val num" :value="status.enemy.conquest" :enabled="animations" />
              </span>
              <span class="m-right">
                <span
                  v-if="enemyNote"
                  class="eta-pill num"
                  :class="{ bad: conquestDelta(status.enemy) > 0, good: conquestDelta(status.enemy) < 0 }"
                >{{ enemyNote }}</span>
                <span class="m-label">占点</span>
              </span>
            </div>
            <div class="seg-bar rtl">
              <span v-for="i in 3" :key="'ec'+i" class="seg-track">
                <i class="seg-fill enemy" :class="{ full: conquestSegFill(status.enemy.conquest, i - 1) >= 100 }" :style="{ width: `${conquestSegFill(status.enemy.conquest, i - 1)}%` }" />
              </span>
            </div>
          </div>

          <div class="kill-row" :data-tauri-drag-region="drag" title="敌方本阶段摧毁己方单位总分值">
            <AnimatedNumber class="k-val enemy num" :value="status.enemy.destroyed" :enabled="animations" />
            <span class="m-right">
              <span v-if="status.enemy.killStars" class="star-pips">{{ stars(status.enemy.killStars) }}</span>
              <span class="m-label">击杀</span>
            </span>
          </div>
        </div>
      </div>

      <!-- 底部点位控制条：呼应原版青色方块 / 红色菱形，居中醒目 -->
      <div class="zone-strip" :data-tauri-drag-region="drag" title="双方当前占领点位数量">
        <span class="zone-pips mine">
          <i v-for="i in status.own.zones" :key="'oz'+i" class="pip-own" />
        </span>
        <span class="zone-count num">
          <span class="mine">{{ status.own.zones }}</span>
          <span class="zone-sep">:</span>
          <span class="enemy">{{ status.enemy.zones }}</span>
        </span>
        <span class="zone-pips enemy">
          <i v-for="i in status.enemy.zones" :key="'ez'+i" class="pip-enemy" />
        </span>
      </div>
      <div v-if="budgetNote" class="budget-line num" :data-tauri-drag-region="drag">{{ budgetNote }}</div>
    </template>

    <template v-else>
      <div class="battle-head">
        <span class="phase">{{ phaseLabel(status.phase) }}</span>
        <span v-if="posture" class="posture-pill" :class="posture.tone">{{ posture.label }}</span>
        <span v-if="status.staleSecs > 0" class="stale-note" title="游戏的计分 HUD 被挡住了。计时和占点分按规则推算，击杀值是挡住之前的。">HUD 被挡 · 推算</span>
        <span class="phase-clock num" title="本阶段剩余时间">{{ clock(status.phaseRemaining) }}</span>
      </div>
      <div class="battle-row" title="本阶段双方击杀值之差。每领先 1000 得一颗击杀星。">
        <span class="label">击杀差</span>
        <AnimatedNumber class="lead" :class="{ gain: status.killLead > 0, loss: status.killLead < 0 }" :value="status.killLead" signed :enabled="animations" />
        <span class="stars"><span class="mine">{{ stars(status.own.killStars) }}</span><span class="enemy">{{ stars(status.enemy.killStars) }}</span></span>
        <span v-if="kNote" class="note num">{{ kNote }}</span>
      </div>
      <div v-if="budgetNote" class="budget-row num">{{ budgetNote }}</div>
      <div class="battle-row" title="双方占点分与占领的点数。占点分每 200 一颗星，阶段结束时结算。">
        <span class="label">占点</span>
        <span class="side mine">
          <AnimatedNumber class="score" :value="status.own.conquest" :enabled="animations" />
          <span class="stars">{{ stars(status.own.conquestStars) }}</span>
          <span v-if="ownNote" class="note num">{{ ownNote }}</span>
        </span>
        <span class="zones num"><span class="mine">{{ status.own.zones }}</span><span class="colon">:</span><span class="enemy">{{ status.enemy.zones }}</span></span>
        <span class="side enemy">
          <span v-if="enemyNote" class="note num">{{ enemyNote }}</span>
          <span class="stars">{{ stars(status.enemy.conquestStars) }}</span>
          <AnimatedNumber class="score" :value="status.enemy.conquest" :enabled="animations" />
        </span>
      </div>
    </template>
  </section>
</template>

<style scoped>
.battle { margin-top: 4px; display: grid; gap: 1px; }
.battle.compact {
  margin-top: 0;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: 3px;
  min-height: 104px;
}

/* ---- 顶部微信息行 ---- */
.hud-meta {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  min-height: 16px;
  line-height: 1;
}
.meta-left {
  display: flex;
  align-items: center;
  gap: 5px;
}
.side-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}
.side-dot.mine { background: var(--bax-friend); }
.side-label {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.04em;
}
.side-label.mine { color: color-mix(in srgb, var(--bax-friend) 88%, #fff); }
.stale-pill {
  padding: 1px 5px;
  border-radius: 3px;
  background: color-mix(in srgb, var(--bax-warn) 22%, transparent);
  color: var(--bax-warn);
  font-size: 10px;
  font-weight: 700;
}
.meta-center {
  display: inline-flex;
  align-items: baseline;
  gap: 5px;
  white-space: nowrap;
}
.phase-tag {
  font-size: 12px;
  font-weight: 700;
  color: #dbe4f0;
  letter-spacing: 0.05em;
}
.meta-sep { color: var(--bax-faint); font-size: 11px; }
.total-time { font-size: 11px; font-weight: 600; color: var(--bax-soft); }
.meta-right { min-width: 1px; }

/* ---- 核心三栏计分板（严格居中镜像） ---- */
.hud-board {
  display: grid;
  grid-template-columns: 1fr 216px 1fr;
  align-items: stretch;
  gap: 8px;
}
.wing {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: 5px;
  padding: 2px 6px;
  border-radius: 4px;
  min-width: 0;
}
.wing.mine {
  background: linear-gradient(90deg, color-mix(in srgb, var(--bax-friend) 10%, transparent) 0%, color-mix(in srgb, var(--bax-friend) 4%, transparent) 100%);
  border-left: 2px solid color-mix(in srgb, var(--bax-friend) 75%, transparent);
}
.wing.enemy {
  background: linear-gradient(270deg, color-mix(in srgb, var(--bax-foe) 10%, transparent) 0%, color-mix(in srgb, var(--bax-foe) 4%, transparent) 100%);
  border-right: 2px solid color-mix(in srgb, var(--bax-foe) 75%, transparent);
}

.metric-block {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.metric-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 4px;
  white-space: nowrap;
  line-height: 1.05;
}
.m-left, .m-right {
  display: inline-flex;
  align-items: baseline;
  gap: 5px;
  min-width: 0;
}
.m-label {
  font-size: 11px;
  font-weight: 600;
  color: var(--bax-soft);
}
.m-val-wrap {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
}
.m-val {
  font-size: 19px;
  font-weight: 800;
  color: #f4f7fb;
  letter-spacing: -0.01em;
}
.star-pips {
  font-size: 12px;
  letter-spacing: 1px;
  color: #f7ca45;
}
.eta-pill {
  padding: 1px 5px;
  border-radius: 3px;
  font-size: 11px;
  font-weight: 700;
  line-height: 1.25;
  background: rgb(255 255 255 / 0.08);
  color: var(--bax-fg);
}
.eta-pill.good {
  background: color-mix(in srgb, var(--bax-good) 22%, transparent);
  color: #7ee8a8;
}
.eta-pill.bad {
  background: color-mix(in srgb, var(--bax-foe) 24%, transparent);
  color: #ff9489;
}

/* 三段占点进度条（每段 200 分 = 1 星） */
.seg-bar {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 3px;
  height: 5px;
}
.seg-bar.rtl { direction: rtl; }
.seg-track {
  position: relative;
  border-radius: 2px;
  overflow: hidden;
  background: rgb(255 255 255 / 0.11);
}
.seg-fill {
  display: block;
  height: 100%;
  border-radius: 2px;
  transition: width 260ms ease;
}
.seg-fill.mine { background: linear-gradient(90deg, #3a86ff, #6bc2ff); }
.seg-fill.mine.full { background: #6bc2ff; }
.seg-fill.enemy { background: linear-gradient(270deg, #e84855, #ff7a6b); }
.seg-fill.enemy.full { background: #ff7a6b; }

.kill-row {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 6px;
  line-height: 1.1;
  white-space: nowrap;
}
.k-val {
  font-size: 16px;
  font-weight: 800;
}
.k-val.mine { color: #a4d2ff; }
.k-val.enemy { color: #ffaea6; }

/* ---- 中央视觉锚点 ---- */
.center-core {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
  padding: 1px 8px 2px;
  border-left: 1px solid rgb(255 255 255 / 0.08);
  border-right: 1px solid rgb(255 255 255 / 0.08);
}
.score-clock-row {
  width: 100%;
  display: grid;
  grid-template-columns: 42px 1fr 42px;
  align-items: center;
  gap: 4px;
}
.total-star {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 25px;
  border-radius: 4px;
  font-size: 15px;
  font-weight: 800;
  white-space: nowrap;
}
.total-star.mine {
  background: color-mix(in srgb, var(--bax-friend) 22%, transparent);
  color: #7cc0ff;
}
.total-star.enemy {
  background: color-mix(in srgb, var(--bax-foe) 22%, transparent);
  color: #ff8e82;
}
.hero-clock {
  text-align: center;
  font-size: 25px;
  font-weight: 800;
  line-height: 1;
  color: #ffffff;
  letter-spacing: 0.02em;
}
.hero-clock.closing { color: #ffd15c; }

.phase-bar {
  width: 100%;
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 3px;
  height: 4px;
}
.phase-seg {
  border-radius: 2px;
  overflow: hidden;
  background: rgb(255 255 255 / 0.13);
}
.phase-fill {
  display: block;
  height: 100%;
  border-radius: 2px;
  transition: width 400ms linear;
}
.phase-fill.done { background: rgb(255 255 255 / 0.48); }
.phase-fill.active { background: #f2a93b; }
.phase-fill.closing { background: #ff5757; }

.lead-pill {
  display: inline-flex;
  align-items: baseline;
  justify-content: center;
  gap: 6px;
  width: 100%;
  padding: 2px 7px;
  border-radius: 4px;
  background: rgb(255 255 255 / 0.06);
  white-space: nowrap;
  line-height: 1.2;
}
.lead-k { font-size: 11px; font-weight: 600; color: var(--bax-soft); }
.lead-v { font-size: 15px; font-weight: 800; color: #f4f7fb; }
.lead-v.gain { color: #6bc2ff; }
.lead-v.loss { color: #ff7a6b; }
.lead-need { font-size: 12px; font-weight: 700; color: #e2eaf4; }

/* ---- 底部点位控制条 ---- */
.zone-strip {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  gap: 10px;
  padding-top: 3px;
  border-top: 1px solid rgb(255 255 255 / 0.07);
  min-height: 20px;
}
.zone-pips {
  display: flex;
  align-items: center;
  gap: 5px;
}
.zone-pips.mine { justify-content: flex-end; }
.zone-pips.enemy { justify-content: flex-start; }
.pip-own {
  display: inline-block;
  width: 9px;
  height: 9px;
  border-radius: 1.5px;
  background: #27e3ff;
}
.pip-enemy {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 1px;
  background: #ff4a5a;
  transform: rotate(45deg);
}
.zone-count {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  font-size: 14px;
  font-weight: 800;
  line-height: 1;
}
.zone-count .mine { color: #54d6ff; }
.zone-count .enemy { color: #ff6b78; }
.zone-sep { color: var(--bax-faint); font-weight: 700; }

.battle.stale .hud-board,
.battle.stale .zone-strip,
.battle.stale .battle-row { opacity: .72; transition: opacity 250ms ease; }

/* ---- 常规窄栏模式 ---- */
.battle-head { display: flex; align-items: baseline; justify-content: space-between; font-size: 11px; color: var(--bax-faint); }
.phase { font-weight: 600; letter-spacing: .04em; }
.stale-note { margin: 0 auto 0 8px; color: var(--bax-warn); }
.phase-clock { font-size: 13px; font-weight: 600; color: var(--bax-overlay-value); transition: color 250ms ease; }
.battle.closing .phase-clock { color: var(--bax-warn); }
.battle-row { display: flex; align-items: baseline; gap: 6px; min-height: 17px; white-space: nowrap; }
.label { flex: none; width: 3.1em; font-size: 11px; color: var(--bax-faint); }
.lead { font-size: 15px; font-weight: 700; color: var(--bax-overlay-value); }
.lead.gain { color: var(--bax-friend); }
.lead.loss { color: var(--bax-foe); }
.mine { --tone: var(--bax-friend); }
.enemy { --tone: var(--bax-foe); }
.stars { font-size: 10px; letter-spacing: 0.5px; color: var(--tone, var(--bax-warn)); }
.stars .mine, .stars .enemy, .zones .mine, .zones .enemy { color: var(--tone); }
.note { margin-left: auto; font-size: 11px; color: var(--bax-faint); }
.side { display: flex; align-items: baseline; gap: 4px; flex: 1 1 0; min-width: 0; }
.side.enemy { justify-content: flex-end; }
.side .note { margin-left: 0; }
.score { font-size: 14px; font-weight: 600; color: var(--tone); }
.zones { flex: none; font-size: 14px; font-weight: 700; }
.colon { margin: 0 1px; color: var(--bax-faint); }
.posture-pill {
  padding: 1px 5px;
  border-radius: 3px;
  font-size: 10px;
  font-weight: 700;
  line-height: 1.25;
  white-space: nowrap;
}
.posture-pill.good { background: color-mix(in srgb, var(--bax-good) 24%, transparent); color: var(--bax-good); }
.posture-pill.warn { background: color-mix(in srgb, var(--bax-warn) 24%, transparent); color: var(--bax-warn); }
.posture-pill.bad { background: color-mix(in srgb, var(--bax-bad) 26%, transparent); color: var(--bax-bad); }
.budget-line {
  text-align: center;
  font-size: 10px;
  color: var(--bax-soft);
  line-height: 1.25;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.budget-row {
  font-size: 11px;
  color: var(--bax-soft);
  line-height: 1.25;
}
</style>
