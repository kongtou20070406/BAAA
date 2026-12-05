// 对局中的战况：外壳从游戏画面顶部的计分 HUD 读出来、再按计分规则推算的结果。
// 对应 src-tauri/src/battle/model.rs 的 BattleStatus。

import { listen } from "@tauri-apps/api/event";
import { shallowRef, type ShallowRef } from "vue";

const BATTLE_EVENT = "bax://battle";

export type BattleAlert = "getKills" | "limitLosses" | "rushZone" | "holdZone";

export interface StarChange {
  /** 维持现状时，多少秒后占点星数变化 */
  secs: number;
  /** 变化后的星数 */
  stars: number;
}

export interface BattleSide {
  conquest: number;
  /** 本阶段的击杀值 */
  destroyed: number;
  zones: number;
  conquestStars: number;
  conquestChange: StarChange | null;
  conquestStarsAtEnd: number;
  killStars: number;
}

export interface BattleStatus {
  phase: number;
  phaseRemaining: number;
  remaining: number;
  /** 蓝色一方 */
  own: BattleSide;
  enemy: BattleSide;
  killLead: number;
  killNeed: number | null;
  killSpare: number | null;
  /** 已进入阶段结束前的提示时段 */
  alertWindow: boolean;
  alerts: BattleAlert[];
  /** 0：刚从画面上读到；大于 0：HUD 被挡住了这么多秒，数值是按规则推算的 */
  staleSecs: number;
}

const battle = shallowRef<BattleStatus | null>(null);
let subscribed = false;

/** 最新的战况；HUD 不在画面上时为 null。 */
export function useBattle(): ShallowRef<BattleStatus | null> {
  if (!subscribed) {
    subscribed = true;
    void listen<BattleStatus | null>(BATTLE_EVENT, (event) => {
      battle.value = event.payload;
    });
  }
  return battle;
}
