import { ReplayStage, type Projection } from "./stage";
import type { ReplayTheme } from "./theme";
import type { ReplayViewer } from "./viewer";
import { teamPalette } from "./player-palette";
import template from "./trail-map.html?raw";
import "./trail-map.css";
import { ammoColor, buildTrails } from "./trail-geometry";

type TrailSettings = { opacity: string; ammo: boolean; light: string; boxes: boolean; names: boolean; mode: string; drag: string };
const previous = new WeakMap<ReplayViewer, TrailSettings>();

export function mountTrailMap(viewer: ReplayViewer, theme: ReplayTheme, container: HTMLElement,
                             save: HTMLButtonElement, prefix: string) {
  const scene = viewer.scene, surface = viewer.surfaceSnapshot();
  if (!scene || !surface) throw new Error("请先载入对局。");
  container.innerHTML = template;
  const get = <T extends HTMLElement = HTMLElement>(id: string) => container.querySelector<T>(".rv-trail-" + id)!;
  const input = (id: string) => get<HTMLInputElement>(id);
  const select = (id: string) => get<HTMLSelectElement>(id);
  const host = get("stage"), overlay = get<HTMLCanvasElement>("overlay");
  const status = get("status"), settings = get("settings");
  const settingsToggle = document.createElement("button");
  settingsToggle.type = "button";
  settingsToggle.className = "rv-trail-settings-toggle";
  container.append(settingsToggle);
  const projection = select("projection"), blur = input("blur"), opacity = input("opacity");
  const ammo = input("ammo"), light = input("light"), boxes = input("box"), names = input("name");
  const mode = select("colors"), drag = select("drag");
  const saved = previous.get(viewer);
  if (saved) {
    opacity.value = saved.opacity;
    ammo.checked = saved.ammo;
    light.value = saved.light;
    boxes.checked = saved.boxes;
    names.checked = saved.names;
    mode.value = saved.mode;
    drag.value = saved.drag;
  }
  const abort = new AbortController();
  const listen = (el: EventTarget, event: string, fn: EventListener) => el.addEventListener(event, fn, { signal: abort.signal });
  settings.hidden = false;
  settingsToggle.textContent = "收起设置";
  settingsToggle.setAttribute("aria-expanded", "true");
  status.textContent = "正在生成轨迹…";
  save.disabled = true;
  let cleanup = () => {};
  let refreshColors: (theme: ReplayTheme) => void = () => {};
  function dispose() {
    previous.set(viewer, { opacity: opacity.value, ammo: ammo.checked, light: light.value,
      boxes: boxes.checked, names: names.checked, mode: mode.value, drag: drag.value });
    abort.abort();
    cleanup();
    container.replaceChildren();
  }
  try {
    const stage = new ReplayStage(host, theme);
    cleanup = () => stage.dispose();
    stage.attachControls({ panOnDrag: () => drag.value === "pan" });
    const layers = buildTrails(stage, scene, surface);
    stage.onFrame = layers.composite.render;
    cleanup = () => { layers.dispose(); stage.dispose(); };
    let colors = viewer.trailColors();
    let styles = colors.styles ?? teamPalette(theme).stylesFor(scene.players);
    refreshColors = nextTheme => {
      theme = nextTheme;
      colors = viewer.trailColors();
      styles = colors.styles ?? teamPalette(theme).stylesFor(scene.players);
      stage.setTheme(theme);
      applySettings();
    };
    const roster = [...scene.players].sort((a, b) => a.id - b.id);
    const players = new Map(roster.map(p => [p.id, p]));
    const title = scene.mapName || scene.map || "未知地图";

    function applySettings() {
      stage.setProjection(projection.value as Projection);
      stage.setDepthOfField(blur.valueAsNumber / 100);
      light.disabled = !ammo.checked;
      for (const slider of [blur, opacity, light]) slider.parentElement!.querySelector("output")!.value = slider.value + "%";
      for (const { player, object } of layers.units) {
        const team = players.get(player)?.team;
        object.material.color.set((mode.value === "team" && team ? colors.teams[team] : styles.get(player)?.color) ?? theme.players.neutral);
        object.material.opacity = opacity.valueAsNumber / 100;
        object.visible = object.material.opacity > 0;
      }
      for (const [object, gain] of [[layers.missiles, 0.8], [layers.fire, 0.45]] as const) {
        object.material.opacity = light.valueAsNumber / 100 * gain;
        object.visible = ammo.checked && object.material.opacity > 0;
      }
      layers.zones.visible = boxes.checked;
      stage.invalidate();
    }

    function syncView() {
      const view = viewer.stage.viewSnapshot();
      stage.focus.copy(view.focus); stage.yaw = view.yaw; stage.tilt = view.tilt; stage.span = view.span;
      projection.value = view.projection; blur.value = String(Math.round(view.blur * 100));
      applySettings();
    }

    // 预览与导出都在同一逻辑视口绘制图例、文字，再按设备或 PNG 的像素密度缩放。
    // 文字与底板取查看器的画面层配色（viewer.css），与回放画面上的读数一致。
    function drawOverlay(ctx: CanvasRenderingContext2D) {
      const w = stage.width, h = stage.height;
      const hud = viewer.hudStyle();
      ctx.save();
      ctx.scale(ctx.canvas.width / w, ctx.canvas.height / h);
      ctx.font = `600 13px ${hud.font}`;
      if (names.checked) for (const label of layers.labels) {
        const p = stage.toScreen(label.center);
        if (!p) continue;
        ctx.textAlign = "center";
        ctx.lineWidth = 3; ctx.strokeStyle = hud.ground; ctx.fillStyle = hud.fg;
        ctx.strokeText(label.name, p.x, p.y); ctx.fillText(label.name, p.x, p.y);
      }
      ctx.textAlign = "left";
      const cols = mode.value === "team" ? 1 : Math.max(1, Math.min(5, Math.floor((w - 86) / 108)));
      const cell = Math.min(138, (w - 86) / cols);
      const rows = (["alpha", "bravo"] as const).map(team => {
        const entries = mode.value === "team" ? [{ name: "单位路线", color: colors.teams[team] }]
          : roster.filter(p => p.team === team).map(p => ({ name: p.name || String(p.id), color: styles.get(p.id)?.color ?? theme.players.neutral }));
        return { team, entries, count: Math.max(1, Math.ceil(entries.length / cols)) };
      });
      const boxH = 34 + rows.reduce((n, r) => n + r.count * 18, 0);
      const y = h - boxH - 8;
      const maxEntries = Math.min(cols, Math.max(1, ...rows.map(r => r.entries.length)));
      const boxW = Math.min(w - 16, Math.max(250, 70 + maxEntries * cell));
      ctx.save(); ctx.globalAlpha = 0.83; ctx.fillStyle = hud.ground; ctx.fillRect(8, y, boxW, boxH); ctx.restore();
      ctx.fillStyle = hud.fg; ctx.fillText(title, 18, y + 19, boxW - 110);
      if (ammo.checked && light.valueAsNumber > 0) {
        ctx.fillStyle = ammoColor; ctx.textAlign = "right"; ctx.fillText("弹药 " + light.value + "%", boxW - 3, y + 19); ctx.textAlign = "left";
      }
      let top = y + 39;
      ctx.font = `12px ${hud.font}`;
      for (const { team, entries, count } of rows) {
        ctx.fillStyle = hud.soft; ctx.fillText(team === "alpha" ? "Alpha" : "Bravo", 18, top);
        entries.forEach((entry, i) => {
          const x = 62 + i % cols * cell, baseline = top + Math.floor(i / cols) * 18;
          ctx.fillStyle = entry.color; ctx.fillRect(x, baseline - 5, 10, 3);
          ctx.fillStyle = hud.fg; ctx.fillText(entry.name, x + 14, baseline, cell - 17);
        });
        top += count * 18;
      }
      ctx.restore();
    }
    stage.afterFrame = () => {
      const canvas = stage.renderer.domElement;
      if (overlay.width !== canvas.width || overlay.height !== canvas.height) {
        overlay.width = canvas.width; overlay.height = canvas.height;
      }
      const ctx = overlay.getContext("2d")!;
      ctx.clearRect(0, 0, overlay.width, overlay.height);
      drawOverlay(ctx);
    };

    listen(settings, "input", applySettings);
    listen(get("sync"), "click", syncView);
    listen(get("fit"), "click", () => {
      projection.value = "orthographic"; stage.yaw = 0; stage.tilt = Math.PI / 2;
      applySettings();
      stage.fit({ xmin: layers.extent.min.x, xmax: layers.extent.max.x, zmin: layers.extent.min.z, zmax: layers.extent.max.z });
      stage.maxSpan = Math.max(stage.span * 2, stage.maxSpan);
    });
    listen(get("plus"), "click", () => stage.zoomAt(0.78));
    listen(get("minus"), "click", () => stage.zoomAt(1 / 0.78));
    listen(settingsToggle, "click", () => {
      settings.hidden = !settings.hidden;
      settingsToggle.textContent = settings.hidden ? "展开设置" : "收起设置";
      settingsToggle.setAttribute("aria-expanded", String(!settings.hidden));
    });
    listen(save, "click", () => {
      const view = { width: stage.width, height: stage.height };
      const ratio = 1920 / Math.max(view.width, view.height);
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.round(view.width * ratio));
      canvas.height = Math.max(1, Math.round(view.height * ratio));
      try {
        stage.beginCapture(view, canvas); stage.updateCamera(); layers.composite.render(); stage.renderScene();
        const ctx = canvas.getContext("2d")!;
        ctx.drawImage(stage.renderer.domElement, 0, 0, canvas.width, canvas.height);
        drawOverlay(ctx);
        canvas.toBlob(blob => {
          if (!blob) { status.textContent = "PNG 生成失败，请重试。"; return; }
          const a = document.createElement("a");
          a.href = URL.createObjectURL(blob); a.download = prefix + "-" + scene.match + "-trails.png";
          a.click(); setTimeout(() => URL.revokeObjectURL(a.href), 60000);
        });
      } catch {
        status.textContent = "PNG 生成失败，请重试。";
      } finally { stage.endCapture(); }
    });
    syncView();
    if (surface.minimap) status.textContent = "正在载入轨迹图底图…";
    void layers.minimapReady.then(hasMinimap => {
      if (abort.signal.aborted) return;
      status.textContent = hasMinimap
        ? "弹药层包含记录的导弹轨迹和推算的射弹轨迹。"
        : "底图不可用，保存的 PNG 将使用当前地形。";
      save.disabled = false;
    });
  } catch (error) {
    cleanup(); cleanup = () => {};
    status.textContent = "无法生成轨迹图：" + (error as Error).message;
  }
  return { dispose, refreshColors };
}
