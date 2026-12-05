// 全兵种 1.3.0 光学 / 隐蔽 / 防空雷达 / 机动与防护参数目录（自包含于 src/replay/，遵循 ADR-0019 零外部依赖）。
// 游戏世界坐标与 UI 显示米数的换算为 1 世界单位（wu）= 2 UI 米（已由 FOWToolConfig 与回放实录弹道核验）。

import raw from "./unit-specs.json";

export interface FowGameConfig {
  readonly worldToDisplayScale: number;
  readonly forest: { readonly opacity: number; readonly multiplay: number; readonly heightWu: number; readonly cover: number };
  readonly building: { readonly opacity: number; readonly multiplay: number; readonly heightWu: number; readonly cover: number };
  readonly smoke: { readonly opacity: number; readonly multiplay: number; readonly heightWu: number; readonly cover: number };
  readonly minDetectionDistWu: number;
  readonly spottedPenalty: number;
  readonly maxFlash: number;
  readonly maxAntiVisible: number;
  readonly planeLowAltWu: number;
  readonly planeHighAltWu: number;
}

export const FOW_CONFIG: FowGameConfig = raw.fowConfig;

export interface UnitGameSpec {
  readonly id: number;
  /** 对地光学（UI 显示米） */
  readonly opticsGround: number;
  /** 对低空光学（直升机/低飞战机，UI 显示米） */
  readonly opticsLowAlt: number;
  /** 对高空光学（高空战机/战略无人机，UI 显示米） */
  readonly opticsHighAlt: number;
  /** 隐蔽除数倍率（1.0 = 普通载具，2.5 = 侦察/隐身，3.0 = 狙击手） */
  readonly stealth: number;
  /** 开启防空雷达时对低空探测距离（UI 显示米；0 表示无防空搜索雷达） */
  readonly radarLowAlt: number;
  /** 开启防空雷达时对高空探测距离（UI 显示米） */
  readonly radarHighAlt: number;
  /** 是否属于防空搜索雷达平台（SAM / SHORAD / 宙斯盾驱逐舰，共 25 型） */
  readonly isAirDefenseRadar: boolean;
  readonly cost: number;
  readonly hp: number;
  readonly armor: number;
  readonly frontKinArmor: number;
  readonly speedRoad: number;
  readonly speedOffroad: number;
  readonly weightKg: number;
  readonly lengthM: number;
  readonly widthM: number;
  readonly heightM: number;
  readonly countryId: number;
}

type RawTuple = [
  number, number, number, number, number, number,
  number, number, number, number, number, number,
  number, number, number, number, number,
];

const specMap = new Map<number, UnitGameSpec>();
const rawUnits = raw.units as unknown as Record<string, RawTuple>;

for (const [idStr, tuple] of Object.entries(rawUnits)) {
  const id = Number(idStr);
  const radarLowAlt = tuple[4];
  const radarHighAlt = tuple[5];
  const isAirDefenseRadar = radarLowAlt > 0 || radarHighAlt > 0;
  specMap.set(id, {
    id,
    opticsGround: tuple[0],
    opticsLowAlt: tuple[1],
    opticsHighAlt: tuple[2],
    stealth: tuple[3],
    radarLowAlt,
    radarHighAlt,
    isAirDefenseRadar,
    cost: tuple[6],
    hp: tuple[7],
    armor: tuple[8],
    frontKinArmor: tuple[9],
    speedRoad: tuple[10],
    speedOffroad: tuple[11],
    weightKg: tuple[12],
    lengthM: tuple[13],
    widthM: tuple[14],
    heightM: tuple[15],
    countryId: tuple[16],
  });
}

export const unitSpecsTable: ReadonlyMap<number, UnitGameSpec> = specMap;

export function unitSpecById(unitId: number): UnitGameSpec | undefined {
  return specMap.get(unitId);
}

/** UI 显示米数 -> 游戏/回放世界坐标单位（1 wu = 2 UI m）。 */
export function worldUnitsFromMeters(uiMeters: number): number {
  return uiMeters / FOW_CONFIG.worldToDisplayScale;
}

/** 游戏/回放世界坐标单位 -> UI 显示米数（1 wu = 2 UI m）。 */
export function metersFromWorldUnits(worldUnits: number): number {
  return worldUnits * FOW_CONFIG.worldToDisplayScale;
}
