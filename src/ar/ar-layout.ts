export const PIN_COLORS = {
  own_recon: "#38E8C6",
  own_aa: "#5BB8FF",
  enemy_recon: "#FFB03B",
  enemy_aa: "#FF5A5F",
  capture_priority: "#FFD659",
} as const;

export type ArPinKind = keyof typeof PIN_COLORS;

export interface ArPin {
  id: string;
  kind: ArPinKind;
  label: string;
  tag?: string | null;
  priority: number;
  u: number;
  v: number;
  depth: number;
  scale: number;
}

export interface ArFrame {
  locked: boolean;
  phase: 1 | 2 | 3;
  opacity: number;
  overlayOpen: boolean;
  pins: ArPin[];
}

export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export const NMS_RADIUS = 68;
export const STEM_HEIGHT = 12;
export const PILL_HEIGHT = 20;
export const PILL_INSET = 7;
export const TAG_GAP = 5;
export const LABEL_FONT = '500 12px "Microsoft YaHei UI", "Microsoft YaHei", sans-serif';
export const TAG_FONT = '500 10px "Microsoft YaHei UI", "Microsoft YaHei", sans-serif';
export const FADE_MS = 150;
// A healthy sample arrives in 50–67 ms. Leave a compositor interval before
// the 150 ms deadline when the native event stream itself has stalled.
export const FRAME_GRACE_MS = 90;
export const STALE_CLEAR_MS = 135;

const NEAR_DEPTH = 500;
const FAR_DEPTH = 6500;

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));
const finite = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const record = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === "object";
const isKind = (value: unknown): value is ArPinKind =>
  typeof value === "string" && Object.hasOwn(PIN_COLORS, value);

export function measureArPill(pin: ArPin, measureText: (text: string, font: string) => number) {
  const labelWidth = measureText(pin.label, LABEL_FONT);
  const tagWidth = pin.tag ? TAG_GAP + measureText(pin.tag, TAG_FONT) : 0;
  return Math.ceil(labelWidth + tagWidth) + 2 * PILL_INSET;
}

function readPin(value: unknown): ArPin | null {
  if (!record(value)) return null;
  const { id, kind, label, tag, priority, u, v, depth, scale } = value;
  if (typeof id !== "string" || !isKind(kind) || typeof label !== "string" ||
      !id || !label.trim() || !finite(priority) || !finite(u) || !finite(v) ||
      !finite(depth) || !finite(scale) || u < 0 || u > 1 || v < 0 || v > 1 ||
      depth < 0 || scale <= 0) return null;
  return { id, kind, label, tag: kind === "capture_priority" && typeof tag === "string" ? tag : null,
    priority, u, v, depth, scale };
}

export function parseArFrame(value: unknown): ArFrame | null {
  if (!record(value)) return null;
  const { locked, phase, opacity, overlayOpen, pins } = value;
  if (typeof locked !== "boolean" || (phase !== 1 && phase !== 2 && phase !== 3) ||
      typeof overlayOpen !== "boolean" || !finite(opacity) || !Array.isArray(pins)) return null;
  return {
    locked, phase, overlayOpen, opacity: clamp(opacity, 0, 1),
    pins: pins.map(readPin).filter((pin): pin is ArPin => pin !== null),
  };
}

export function hudExclusions(width: number, height: number, overlayOpen: boolean): Rect[] {
  const zones = [
    { left: 0, top: 0, right: width, bottom: height * .11 },
    { left: 0, top: height * .70, right: width * .19, bottom: height },
    { left: 0, top: height * .88, right: width, bottom: height },
  ];
  if (overlayOpen) zones.push({ left: width * .78, top: 0, right: width, bottom: height * .55 });
  return zones;
}

function intersects(a: Rect, b: Rect) {
  return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
}

export interface PlacedArPin extends ArPin {
  x: number;
  y: number;
  pill: Rect;
  extent: Rect;
  ringWidth: number;
  ringHeight: number;
  alpha: number;
}

export function layoutArPins(
  frame: ArFrame,
  width: number,
  height: number,
  measurePill: (pin: ArPin) => number,
): PlacedArPin[] {
  const { locked, pins, opacity, overlayOpen } = frame;
  if (!locked || !finite(width) || !finite(height) || width <= 0 || height <= 0 || !finite(opacity)) return [];
  const hull = hudExclusions(width, height, overlayOpen);
  const accepted: PlacedArPin[] = [];
  const seen = new Set<string>();
  const sorted = [...pins].sort((a, b) => b.priority - a.priority || a.depth - b.depth ||
    (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));

  for (const pin of sorted) {
    if (![pin.u, pin.v, pin.scale, pin.depth, pin.priority].every(finite) ||
        pin.u < 0 || pin.u > 1 || pin.v < 0 || pin.v > 1 ||
        pin.scale <= 0 || pin.depth < 0) continue;
    const x = pin.u * width;
    const y = pin.v * height;
    const scale = clamp(pin.scale, .55, 1.6);
    const ringWidth = 28 * scale;
    const ringHeight = 10 * scale;
    const pillWidth = measurePill(pin);
    if (!finite(pillWidth) || pillWidth <= 0 || seen.has(pin.id)) continue;
    const bottom = y - ringHeight / 2 - STEM_HEIGHT;
    const pill = { left: x - pillWidth / 2, right: x + pillWidth / 2, top: bottom - PILL_HEIGHT, bottom };
    const pulse = pin.kind === "capture_priority" ? 1.12 : 1;
    const outer = pin.kind === "capture_priority" || pin.kind === "own_aa";
    const ringHalfWidth = (ringWidth / 2 + (outer ? 4 : 0)) * pulse;
    const ringHalfHeight = (ringHeight / 2 + (outer ? 2 : 0)) * pulse;
    const halfWidth = Math.max(ringHalfWidth, pillWidth / 2) + 2;
    const extent = {
      left: x - halfWidth, right: x + halfWidth,
      top: Math.min(pill.top, y - ringHalfHeight) - 2, bottom: y + ringHalfHeight + 2,
    };
    if (extent.left < 4 || extent.right > width - 4 || extent.top < 4 ||
        extent.bottom > height - 4 || hull.some((rect) => intersects(rect, extent))) continue;
    if (accepted.some((other) => intersects(other.pill, pill) ||
        (other.x - x) ** 2 + (other.y - y) ** 2 < NMS_RADIUS ** 2)) continue;
    const distance = clamp((pin.depth - NEAR_DEPTH) / (FAR_DEPTH - NEAR_DEPTH), 0, 1);
    const falloff = .88 - .43 * distance ** 2 * (3 - 2 * distance);
    accepted.push({
      ...pin, x, y, pill, extent, ringWidth, ringHeight,
      alpha: clamp(opacity, 0, 1) * falloff,
    });
    seen.add(pin.id);
  }
  return accepted;
}
