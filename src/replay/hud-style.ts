// 画布上画的读数（击毁报幕、轨迹图的图例与点位名、导出视频的标题）与 HTML 读数共用 viewer.css 的画面层变量，
// 嵌入方换了配色（BAX 跟随皮肤）时两者保持一致。变量可能写成 var() 或 color-mix()，先交给浏览器算成画布认得的颜色。

export interface HudStyle {
  /** 字体族，不含字号与字重。 */
  font: string;
  /** 读数底板，不透明；画的时候自己乘透明度。 */
  ground: string;
  fg: string;
  soft: string;
}

export const defaultHudStyle: HudStyle = {
  font: '"Segoe UI", "Microsoft YaHei UI", "PingFang SC", system-ui, sans-serif',
  ground: "#09111b",
  fg: "#e6e9ee",
  soft: "#a2abb7",
};

/** 从查看器根节点读取画面层变量。根节点还没挂进页面时返回默认值。 */
export function readHudStyle(root: HTMLElement): HudStyle {
  if (!root.isConnected) return defaultHudStyle;
  const probe = document.createElement("i");
  probe.hidden = true;
  root.append(probe);
  const color = (name: string, fallback: string) => {
    probe.style.color = `var(${name}, ${fallback})`;
    return getComputedStyle(probe).color || fallback;
  };
  const style: HudStyle = {
    font: getComputedStyle(root).getPropertyValue("--rv-font").trim() || defaultHudStyle.font,
    ground: color("--rv-hud", defaultHudStyle.ground),
    fg: color("--rv-hud-fg", defaultHudStyle.fg),
    soft: color("--rv-hud-soft", defaultHudStyle.soft),
  };
  probe.remove();
  return style;
}
