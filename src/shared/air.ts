// 空军计时：己方卡组里的战机卡 + 敌方固定翼多信号追踪，状态全部由外壳维护（ADR-0004）。
// 对应 src-tauri/src/air.rs 的 AirStatus。

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { shallowRef, type ShallowRef } from "vue";

import type { AirDelays, AirReason } from "./air-timers";

const AIR_EVENT = "bax://air";

export interface AirTimerView {
  reason: AirReason;
  /** 返场时损失的血量百分比 */
  lostHp: number;
  startedAt: number;
  readyAt: number;
  /** 是否已经过左侧“战机”页签饼图/可用状态校准 */
  calibrated: boolean;
}

export interface AirCard extends AirDelays {
  key: string;
  unitId: number;
  name: string;
  country: string;
  cost: number;
  nuke: boolean;
  options: string[];
  copies: number;
  airborne: number;
  timers: AirTimerView[];
}

export interface EnemyNukeSuspect {
  playerId: number;
  planes: string[];
  seenGames: number;
  totalGames: number;
}

export interface EnemyThreat {
  unitId: number;
  name: string;
  cost: number;
  destroyed: number;
  outOfAmmo: number;
  options: string[];
  seenGames: number;
  players: number;
  nuke: boolean;
}

/** 一名敌方玩家近期战报里常带的固定翼，最常见的在前；挂在开局名单里这名玩家的那一行 */
export interface EnemyPlayerAir {
  playerId: number;
  /** 读到的这名玩家的 1.3.x 战报场数 */
  games: number;
  planes: { unitId: number; name: string; seenGames: number }[];
}

export type EnemyConfidence = "confirmed" | "likely";

export interface EnemyTimer {
  key: string;
  unitId: number;
  name: string;
  cost: number;
  options: string[];
  startedAt: number;
  readyAt: number;
  readyAtMin: number;
  readyAtMax: number;
  confidence: EnemyConfidence;
  visualHit: boolean;
}

export interface EnemyAirStatus {
  country: string | null;
  intelReports: number;
  spotted: number;
  nukeSuspects: EnemyNukeSuspect[];
  threats: EnemyThreat[];
  players: EnemyPlayerAir[];
  timers: EnemyTimer[];
}

export interface AirborneUnitView {
  cardKey: string;
  unitId: number;
  name: string;
  hpPct: number;
  fuelPct: number;
  returning: boolean;
}

export interface AirStatus {
  gameVersion: string;
  deck: string | null;
  own: AirCard[];
  airborneUnits?: AirborneUnitView[];
  namesKnown: boolean;
  enemy: EnemyAirStatus;
}

const air = shallowRef<AirStatus | null>(null);
let subscribed = false;

export function useAir(): ShallowRef<AirStatus | null> {
  if (!subscribed) {
    subscribed = true;
    void listen<AirStatus>(AIR_EVENT, (event) => {
      air.value = event.payload;
    });
    invoke<AirStatus | null>("get_air_status").then((status) => {
      air.value ??= status;
    }).catch(() => {});
  }
  return air;
}
