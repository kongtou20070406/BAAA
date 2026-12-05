// 回放画面的视觉变量。渲染器只从这里取颜色与尺寸，换主题就是换一份 ReplayTheme（docs/reference/replay-visuals.md）。
// 玩家色按观察者划分：本机蓝、队友绿、对手红橙，取自游戏默认的单位配色并为半透明的全息模型提亮了暗色档。
// 阵营色（Alpha/Bravo）只用于目标区归属。

import type { ProjectileKind } from "./models";

export interface ReplayThemeStyle {
  /** 地表写实细节（7.5m 底图凹凸 + 坡面地质纹）权重：0 = 极简简报，1 = 3D 写实简报。 */
  realism: number;
  /** 建筑立面与屋面写实细节（混凝土色差、窗格、挑檐、焦油缝与 HVAC）：0 = 纯体块，1 = 写实建筑。 */
  buildingDetail: number;
  /** 1.0× 真实高程下的法线斜率增益（不改变任何顶点高度）。 */
  reliefGain: number;
  /** 地形与街区环境遮蔽（AO）深度。 */
  aoDepth: number;
  /** 方向性山体/建筑投影深度。 */
  shadowDepth: number;
  /** 地表分类盖色强度（道路/建成区；写实模式适当透出卫星标线与肌理）。 */
  coverBlend: number;
  /** 战术坐标网格不透明度。 */
  gridAlpha: number;
  /** 高程等高线不透明度。 */
  contourAlpha: number;
}

export interface ReplayTheme {
  id: string;
  label: string;
  /** 画布底色，也是地图边缘渐隐的颜色。 */
  background: string;
  /** 渲染风格参数（区分「简略简报」与「3D 写实简报」着色与建筑细节）。 */
  style?: ReplayThemeStyle;
  terrain: {
    /** 底图亮度从暗到亮映射到这两色之间。 */
    low: string;
    high: string;
    /** 底图亮度的伽马，越大暗部越多。 */
    gamma: number;
    /** 山体明暗（由三角面法线求得）的强度。 */
    relief: number;
    /** 底图自然色的混合比例与水面反光强度。 */
    colorMix?: number;
    waterSpec?: number;
    grid: string;
    gridSpacing: number;
    contour: string;
    contourInterval: number;
    /** 地表分类（有分类图的地图）：林地、道路与跑道、水面、建成区。 */
    forest: string;
    road: string;
    water: string;
    built: string;
    /** 林冠的视差高度（米）：斜视时林地像一层略高于地面的树冠。 */
    canopy: number;
    /** 林冠顶面与侧壁的不透明度：半透明，底图的起伏透得出来。 */
    canopyAlpha: number;
    canopyWallAlpha: number;
  };
  buildings: { side: string; roof: string };
  /** 步兵驻守的建筑：玩家色描边的屏幕宽度与墙面染色比例。 */
  garrison: { outlinePx: number; tint: number };
  objective: { neutral: string; alpha: string; bravo: string };
  players: { self: string; transferred: string; allies: string[]; enemies: string[]; neutral: string };
  unit: {
    /** 全息模型：迎面的填充不透明度、掠射边缘的亮边强度、扫描线深度。 */
    fill: number;
    rim: number;
    scan: number;
    /** 脚下光斑的不透明度。 */
    pad: number;
    /** 完全处在林地里的单位：填充不透明度的基线乘数，以及在它之下缓慢闪烁的幅度。 */
    cover: number;
    coverFlicker: number;
    /** 被击毁、尚未移除的残骸。 */
    wreck: string;
    wreckOpacity: number;
  };
  /** 近期轨迹：按速度分三档的时长（秒），亮芯与柔光的屏幕宽度（像素），亮度增益，单位一端由暗渐亮的长度（模型长边的倍数）。 */
  trail: { groundSeconds: number; airSeconds: number; jetSeconds: number; corePx: number; glowPx: number; gain: number; head: number };
  /** 射弹：弹体统一用 body，弹头或尾焰与尾迹按种类取色。 */
  projectile: { body: string } & Record<ProjectileKind, string>;
  /** 炮弹、航弹、火箭弹的落点圈。 */
  impact: string;
  flash: string;
  pulse: { ring: string; core: string };
  select: { ring: string; hover: string };
  light: { dir: [number, number, number]; ambient: number; diffuse: number; sky: number };
}

export const briefingTheme: ReplayTheme = {
  id: "briefing",
  label: "简略简报",
  background: "#08101a",
  style: {
    realism: 0.0,
    buildingDetail: 0.0,
    reliefGain: 2.4,
    aoDepth: 0.45,
    shadowDepth: 0.28,
    coverBlend: 0.72,
    gridAlpha: 0.34,
    contourAlpha: 0.52,
  },
  terrain: {
    low: "#0b1623",
    high: "#324960",
    gamma: 1.22,
    relief: 0.48,
    colorMix: 0,
    waterSpec: 0.08,
    grid: "#2e4860",
    gridSpacing: 250,
    contour: "#355570",
    contourInterval: 20,
    forest: "#102d26",
    road: "#43617c",
    water: "#09203a",
    built: "#1c2e40",
    canopy: 9,
    canopyAlpha: 0.5,
    canopyWallAlpha: 0.7,
  },
  buildings: { side: "#24374a", roof: "#4b6680" },
  garrison: { outlinePx: 2.2, tint: 0.62 },
  objective: { neutral: "#f2f6fa", alpha: "#5ea8ff", bravo: "#ff4040" },
  players: {
    self: "#2a9bff",
    transferred: "#69d0f1",
    allies: ["#2abe66", "#12a882", "#5ccf3c", "#47eb89", "#a6e3b8"],
    // 对手全部落在红色系：纯红、珊瑚红、玫红、深红、品红，不用黄、橙，免得和队友的绿、炮弹的琥珀混淆
    enemies: ["#ff2b2b", "#ff6f5c", "#ff4f93", "#c8142f", "#c02eb0"],
    neutral: "#c9d3dc",
  },
  unit: { fill: 0.52, rim: 0.95, scan: 0.16, pad: 0.24, cover: 0.86, coverFlicker: 0.5, wreck: "#e4ecf4", wreckOpacity: 0.36 },
  trail: { groundSeconds: 14, airSeconds: 9, jetSeconds: 3.5, corePx: 1.6, glowPx: 7, gain: 1.3, head: 1.6 },
  projectile: {
    body: "#dfe7ef",
    missile: "#ffffff",
    bomb: "#ff3d5e",
    indirect: "#ffa31a",
    rocket: "#ff5a1f",
    shell: "#fff4d6",
    bullet: "#ffd25e",
  },
  impact: "#ffa64d",
  flash: "#ffcf8a",
  pulse: { ring: "#ffd9a8", core: "#ff8a3d" },
  select: { ring: "#ffffff", hover: "#dfe9f2" },
  // 水平方位 (-0.56, 0.55) 与 terrain.ts 烘焙方向 (-0.62, 0.66) 对齐，消除建筑受光面与地面投影错角
  light: { dir: [-0.56, 0.62, 0.55], ambient: 0.34, diffuse: 0.6, sky: 0.16 },
};

export const satelliteTheme: ReplayTheme = {
  ...briefingTheme,
  id: "satellite",
  label: "3D 写实简报",
  background: "#0b1116",
  style: {
    realism: 1.0,
    buildingDetail: 1.0,
    reliefGain: 3.8,
    aoDepth: 0.82,
    shadowDepth: 0.62,
    coverBlend: 0.48,
    gridAlpha: 0.16,
    contourAlpha: 0.24,
  },
  terrain: {
    ...briefingTheme.terrain,
    low: "#1e2720", high: "#5c666a", gamma: 1.12, relief: 0.52,
    colorMix: 0.86, waterSpec: 0.36, grid: "#3a454a", contour: "#4e5856", contourInterval: 15,
    forest: "#1e3b24", road: "#4d565e", water: "#102c44", built: "#3a3e44",
  },
  buildings: { side: "#5a5750", roof: "#8d867c" },
  players: {
    self: "#48b7ff",
    transferred: "#87ddff",
    allies: ["#49eb89", "#27cba0", "#93e858", "#69c56c", "#b9f4cb"],
    enemies: ["#ff4d54", "#ff8a73", "#ff68ac", "#e93455", "#e472df"],
    neutral: "#d6d7cf",
  },
};

/** 与应用「热成像」外观相配：冷紫黑底、灰阶地形，本方冷色、对方暖色。 */
export const thermalTheme: ReplayTheme = {
  ...briefingTheme,
  id: "thermal",
  label: "热成像",
  background: "#0c0a12",
  style: {
    realism: 0.0,
    buildingDetail: 0.15,
    reliefGain: 2.4,
    aoDepth: 0.45,
    shadowDepth: 0.25,
    coverBlend: 0.70,
    gridAlpha: 0.30,
    contourAlpha: 0.44,
  },
  terrain: {
    ...briefingTheme.terrain,
    low: "#0d0b14", high: "#4a4757", gamma: 1.1, grid: "#2c2838", contour: "#3a3548",
    forest: "#1c1a26", road: "#4b4759", water: "#100e1e", built: "#2b2838",
  },
  buildings: { side: "#353144", roof: "#635d78" },
  players: {
    self: "#7fd3ff",
    transferred: "#b8ecff",
    allies: ["#58b8ff", "#9ae6ff", "#4f8cff", "#b6c8ff", "#7aa9e8"],
    enemies: ["#ff4d3a", "#ff8a70", "#ff5f9a", "#e0303f", "#e05ad0"],
    neutral: "#c9c5d6",
  },
  unit: { ...briefingTheme.unit, wreck: "#ece8f6" },
  projectile: { ...briefingTheme.projectile, missile: "#fffbe8", shell: "#fff7d6" },
};

export const replayThemes = [briefingTheme, satelliteTheme, thermalTheme];

export type PlayerRole = "self" | "ally" | "enemy" | "neutral";
export interface PlayerStyle { role: PlayerRole; color: string; label: string }

export interface RosterPlayer { id: number; team: number | string }

/** 三种身份的称呼。应用里是本机、队友、对手；独立查看器没有“本机”，观察者称为视角。 */
export const playerLabels = { self: "本机", ally: "队友", enemy: "对手" };

/**
 * 按完整名单和稳定的玩家 ID 分配颜色，筛选单位或换时间都不改变某名玩家的颜色。
 * 同队按 ID 排序取色阶；超出色阶数量时循环使用。
 */
export function assignPlayerStyles(theme: ReplayTheme, players: RosterPlayer[], selfId: number | null, labels = playerLabels) {
  const styles = new Map<number, PlayerStyle>();
  const self = players.find(p => p.id === selfId);
  const homeTeam = self?.team ?? players[0]?.team;
  if (self) styles.set(self.id, { role: "self", color: theme.players.self, label: labels.self });
  const sorted = [...players].sort((a, b) => a.id - b.id);
  let ally = 0, enemy = 0;
  for (const p of sorted) {
    if (styles.has(p.id)) continue;
    if (p.team === homeTeam) {
      styles.set(p.id, { role: "ally", color: theme.players.allies[ally++ % theme.players.allies.length], label: labels.ally });
    } else {
      styles.set(p.id, { role: "enemy", color: theme.players.enemies[enemy++ % theme.players.enemies.length], label: labels.enemy });
    }
  }
  return styles;
}
