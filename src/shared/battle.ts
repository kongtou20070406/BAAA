// 对局中的战况：外壳从游戏画面顶部的计分 HUD 读出来、再按计分规则推算的结果。

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { shallowRef, type ShallowRef } from "vue";
import type { BattleStatus as GeneratedBattleStatus } from "./bindings/BattleStatus";

export type { Alert as BattleAlert } from "./bindings/Alert";
export type { ObjectiveState } from "./bindings/ObjectiveState";
export type { SideStatus as BattleSide } from "./bindings/SideStatus";
export type { StarChange } from "./bindings/StarChange";

const BATTLE_EVENT = "bax://battle";
export type BattleStatus = Omit<GeneratedBattleStatus, "objectiveStates"> & {
  objectiveStates: Partial<GeneratedBattleStatus["objectiveStates"]>;
};

type AddedFields = "objectiveStates" | "phaseRemainingSecs";
type BattlePayload = Omit<BattleStatus, AddedFields> & Partial<Pick<BattleStatus, AddedFields>>;

const battle = shallowRef<BattleStatus | null>(null);
let subscribed = false;

/** 最新的战况；HUD 不在画面上时为 null。 */
export function useBattle(): ShallowRef<BattleStatus | null> {
  if (!subscribed) {
    subscribed = true;
    const accept = (payload: BattlePayload | null) => {
      battle.value = payload && {
        ...payload,
        objectiveStates: Array.isArray(payload.objectiveStates) ? {} : payload.objectiveStates ?? {},
        phaseRemainingSecs: payload.phaseRemainingSecs ?? payload.phaseRemaining,
      };
    };
    let received = false;
    void listen<BattlePayload | null>(BATTLE_EVENT, ({ payload }) => {
      received = true;
      accept(payload);
    }).then(async () => {
      const initial = await invoke<BattlePayload | null>("get_battle_status");
      if (!received) accept(initial);
    }).catch(() => { /* The next live event can still seed this webview. */ });
  }
  return battle;
}
