import { Color } from "three";

import type { PlayerStyle, ReplayTheme, ViewerPalette } from "./index";

/** 目标区固定使用阵营色。单位按本场完整名册、队内玩家 ID 顺序取色。 */
export function teamPalette(theme: ReplayTheme): ViewerPalette {
  const colors = {
    alpha: [theme.players.self, ...theme.players.allies],
    bravo: theme.players.enemies,
  };
  return {
    teams: { alpha: colors.alpha[0], bravo: colors.bravo[0] },
    stylesFor(players) {
      const styles = new Map<number, PlayerStyle>();
      for (const team of ["alpha", "bravo"] as const) {
        const roster = players.filter(p => p.team === team).sort((a, b) => a.id - b.id);
        const swatches = colors[team];
        const rounds = Math.ceil(roster.length / swatches.length);
        roster.forEach(({ id }, i) => {
          const slot = i % swatches.length;
          let color = swatches[slot];
          // 扩展名册超过主题色数量时，在相邻色间插值，避免同队直接重色。
          if (i >= swatches.length) {
            const next = swatches[(slot + 1) % swatches.length];
            const fraction = Math.floor(i / swatches.length) / rounds;
            color = "#" + new Color(color).lerp(new Color(next), fraction).getHexString();
          }
          styles.set(id, { color, label: team === "alpha" ? "Alpha" : "Bravo", role: team === "alpha" ? "ally" : "enemy" });
        });
      }
      return styles;
    },
  };
}
