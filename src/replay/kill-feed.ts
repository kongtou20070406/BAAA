import atlasUrl from "./caption-icons.webp";
import atlas from "./caption-icons.json";
import type { HudStyle } from "./hud-style";
import { clock } from "./playback";
import { lowerBound, type ReplayScene, type SceneUnit } from "./scene";
import type { PlayerStyle, ReplayTheme } from "./theme";

const lifetime = 6;
const rowHeight = 24;
const gap = 2;
const slots = new Map(atlas.files.map((name, i) => [name, i]));
const baseIcons: Record<string, number> = atlas.base;
let image: Promise<HTMLImageElement | null> | undefined;

export function loadCaptionIcons() {
  return image ??= (async () => {
    const img = new Image();
    img.src = atlasUrl;
    try { await img.decode(); return img; } catch { return null; }
  })();
}

export function activeKills(scene: ReplayScene, time: number, limit: number) {
  const end = lowerBound(scene.deaths, time, d => d[0]);
  let last = end;
  while (last < scene.deaths.length && scene.deaths[last][0] === time) last++;
  const rows = [];
  for (let i = last - 1; i >= 0 && rows.length < limit; i--) {
    const [at, source, target] = scene.deaths[i];
    if (time - at >= lifetime) break;
    const victim = scene.byId.get(target);
    if (victim) rows.push({ at, killer: scene.byId.get(source), victim });
  }
  return rows.reverse();
}

type FeedLayout = { rows: ReturnType<typeof activeKills>; width: number; height: number; scale: number };
function fitted(ctx: CanvasRenderingContext2D, text: string, width: number) {
  if (ctx.measureText(text).width <= width) return text;
  let end = text.length;
  while (end && ctx.measureText(text.slice(0, end) + "…").width > width) end--;
  return end ? text.slice(0, end) + "…" : "";
}

export class KillFeed {
  sizePercent = 50;
  opacityPercent = 100;
  private icons: HTMLImageElement | null = null;
  async ready() { this.icons = await loadCaptionIcons(); }

  layout(scene: ReplayScene, time: number, w: number, h: number): FeedLayout {
    const available = Math.max(1, w - 36);
    const baseWidth = Math.min(396, available);
    // On a narrow viewport, keep enough room for both icons and costs before enlarging the text.
    const scale = Math.min(this.sizePercent / 50, available / Math.min(232, baseWidth));
    const width = Math.min(available, baseWidth * scale);
    const step = (rowHeight + gap) * scale;
    if (!step || !this.opacityPercent) return { rows: [], width, height: 0, scale };
    const capacity = Math.max(1, Math.min(8, Math.floor(h * 0.46 / step)));
    const rows = activeKills(scene, time, capacity);
    return { rows, width, height: rows.length * step, scale };
  }

  render(canvas: HTMLCanvasElement, layout: FeedLayout, time: number, pixelRatio: number,
         styles: Map<number, PlayerStyle>, theme: ReplayTheme, hud: HudStyle, reduceMotion: boolean) {
    const { rows, scale } = layout;
    // 文字与底板取画面层的配色（viewer.css），名称取玩家色
    const font = hud.font;
    if (!rows.length) return;
    const pixelsWide = Math.max(1, Math.round(layout.width * pixelRatio));
    const pixelsHigh = Math.max(1, Math.round(layout.height * pixelRatio));
    if (canvas.width !== pixelsWide) canvas.width = pixelsWide;
    if (canvas.height !== pixelsHigh) canvas.height = pixelsHigh;
    const ctx = canvas.getContext("2d")!;
    ctx.resetTransform();
    ctx.clearRect(0, 0, pixelsWide, pixelsHigh);
    const width = layout.width / scale;
    let bottom = rows.length * (rowHeight + gap);
    ctx.setTransform(pixelsWide / width, 0, 0, pixelsHigh / bottom, 0, 0);
    const stamp = width >= 350 ? 34 : 0;
    const middle = 14;
    const sideWidth = (width - stamp - middle) / 2;
    const right = stamp + sideWidth + middle;
    const iconWidth = width >= 290 ? 36 : 28;
    const iconHeight = iconWidth * atlas.height / atlas.width;
    const side = (unit: SceneUnit, x: number, y: number) => {
      const centerY = y + rowHeight / 2;
      const slot = slots.get(unit.thumbnail ?? "") ?? baseIcons[unit.unit];
      ctx.fillStyle = hud.fg;
      if (this.icons && slot !== undefined) {
        const { columns, width: sw, height: sh } = atlas;
        ctx.drawImage(this.icons, slot % columns * sw, Math.floor(slot / columns) * sh, sw, sh,
          x + 4, centerY - iconHeight / 2, iconWidth, iconHeight);
      } else {
        ctx.font = '13px ' + font;
        ctx.fillText("◇", x + 7, centerY);
      }
      const points = (unit.cost ?? "—") + " Pts";
      ctx.font = '600 10px ' + font;
      const pointsX = x + sideWidth - 7 - ctx.measureText(points).width;
      ctx.fillStyle = hud.fg;
      ctx.fillText(points, pointsX, centerY);
      const nameX = x + iconWidth + 8;
      ctx.font = '600 11px ' + font;
      ctx.fillStyle = styles.get(unit.player)?.color ?? theme.players.neutral;
      ctx.fillText(fitted(ctx, unit.name, pointsX - nameX - 5), nameX, centerY);
    };
    ctx.save();
    ctx.textBaseline = "middle";
    ctx.textAlign = "left";
    ctx.shadowBlur = 0;
    for (let i = rows.length - 1; i >= 0; i--) {
      const { at, killer, victim } = rows[i];
      const age = time - at;
      const enter = 1 - (1 - Math.min(1, age / 0.32)) ** 3;
      const leave = Math.min(1, (lifetime - age) / 0.5);
      const continued = !!killer && i > 0 && rows[i - 1].killer?.id === killer.id;
      const top = bottom - rowHeight;
      ctx.save();
      ctx.globalAlpha *= enter * leave;
      ctx.translate(reduceMotion ? 0 : (1 - enter + (1 - leave) ** 2) * 28, 0);
      const start = continued ? right : 0;
      ctx.save();
      ctx.globalAlpha *= 0.55;
      ctx.fillStyle = hud.ground;
      ctx.fillRect(start, top, width - start, rowHeight);
      ctx.restore();
      ctx.fillStyle = styles.get(victim.player)?.color ?? theme.players.neutral;
      ctx.fillRect(width - 2, top, 2, rowHeight);
      if (!continued) {
        const baseline = top + rowHeight / 2;
        if (stamp) {
          ctx.font = '10px ' + font;
          ctx.fillStyle = hud.soft;
          ctx.fillText(clock(at), 5, baseline);
        }
        if (killer) side(killer, stamp, top);
        else {
          ctx.fillStyle = hud.soft;
          ctx.font = '11px ' + font;
          ctx.fillText("击毁者未知", stamp + 5, baseline);
        }
        ctx.font = '600 14px ' + font;
        ctx.fillStyle = hud.soft;
        ctx.fillText("›", right - 10, baseline);
      }
      side(victim, right, top);
      ctx.restore();
      bottom -= (rowHeight + gap) * (reduceMotion ? 1 : enter);
    }
    ctx.restore();
  }
}
