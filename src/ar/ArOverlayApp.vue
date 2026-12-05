<script setup lang="ts">
import { listen } from "@tauri-apps/api/event";
import { computed, onMounted, onUnmounted, ref, shallowRef } from "vue";
import type { CSSProperties } from "vue";
import {
  FADE_MS, FRAME_GRACE_MS, LABEL_FONT, PILL_HEIGHT, PILL_INSET, PIN_COLORS, STALE_CLEAR_MS, STEM_HEIGHT, TAG_FONT, TAG_GAP,
  layoutArPins, measureArPill, parseArFrame,
} from "./ar-layout";
import type { ArFrame, ArPin, PlacedArPin } from "./ar-layout";
import { useArScene } from "./useArScene";

useArScene();

const frame = shallowRef<ArFrame | null>(null);
const lastLocked = shallowRef<ArFrame | null>(null);
const visible = ref(false);
const fadeDuration = ref(FADE_MS);
const width = ref(window.innerWidth);
const height = ref(window.innerHeight);
const context = document.createElement("canvas").getContext("2d");
let stallTimer: number | undefined;
let fadeTimer: number | undefined;
let unlisten: (() => void) | undefined;
let disposed = false;

function resize() {
  width.value = window.innerWidth;
  height.value = window.innerHeight;
}

function measurePill(pin: ArPin) {
  return measureArPill(pin, (text, font) => {
    if (context === null) return (font === TAG_FONT ? 10 : 12) * text.length;
    context.font = font;
    return context.measureText(text).width;
  });
}

const pins = computed(() => {
  const sample = lastLocked.value;
  if (!sample || !frame.value) return [];
  return layoutArPins({
    ...sample, opacity: frame.value.opacity, overlayOpen: frame.value.overlayOpen,
  }, width.value, height.value, measurePill);
});

function fade(duration: number) {
  fadeDuration.value = duration;
  visible.value = false;
}

function clearPins() {
  visible.value = false;
  lastLocked.value = null;
}

function receive(payload: unknown) {
  if (disposed) return;
  const sample = parseArFrame(payload);
  if (!sample) return;
  window.clearTimeout(stallTimer);
  frame.value = sample;
  if (sample.locked) {
    window.clearTimeout(fadeTimer);
    lastLocked.value = sample;
    fadeDuration.value = FADE_MS;
    visible.value = true;
    // Schedule the hard expiry from receipt; a late grace timer cannot prolong it.
    stallTimer = window.setTimeout(() => fade(STALE_CLEAR_MS - FRAME_GRACE_MS), FRAME_GRACE_MS);
    fadeTimer = window.setTimeout(clearPins, STALE_CLEAR_MS);
  } else if (visible.value) {
    window.clearTimeout(fadeTimer);
    fade(FADE_MS);
    fadeTimer = window.setTimeout(clearPins, FADE_MS);
  }
}

onMounted(async () => {
  window.addEventListener("resize", resize);
  resize();
  try {
    const stop = await listen<unknown>("bax://ar-frame", ({ payload }) => receive(payload));
    if (disposed) stop();
    else unlisten = stop;
  } catch {
    // The transparent window stays empty if the native event bridge is unavailable.
  }
});

onUnmounted(() => {
  disposed = true;
  window.removeEventListener("resize", resize);
  window.clearTimeout(stallTimer);
  window.clearTimeout(fadeTimer);
  unlisten?.();
});

const statusText = computed(() => visible.value && frame.value
  ? `AR已锁 · P${frame.value.phase} · ${pins.value.length}点`
  : "AR待机");

const CAPTURE_STEM_BOOST_PX = 16;

function pinStyle(pin: PlacedArPin): CSSProperties {
  const stemHeight = STEM_HEIGHT + (pin.kind === "capture_priority" ? CAPTURE_STEM_BOOST_PX : 0);
  const alpha = pin.kind === "enemy_aa" ? Math.min(1, pin.alpha * 1.16) : pin.alpha;
  return {
    left: `${pin.x}px`,
    top: `${pin.y}px`,
    opacity: alpha,
    color: PIN_COLORS[pin.kind],
    "--stem-height": `${stemHeight}px`,
    "--ring-width": `${pin.ringWidth}px`,
    "--ring-height": `${pin.ringHeight}px`,
    "--pill-width": `${pin.pill.right - pin.pill.left}px`,
  };
}

const styles = computed(() => ({
  "--stem-height": `${STEM_HEIGHT}px`,
  "--pill-height": `${PILL_HEIGHT}px`,
  "--pill-inset": `${PILL_INSET}px`,
  "--tag-gap": `${TAG_GAP}px`,
  "--label-font": LABEL_FONT,
  "--tag-font": TAG_FONT,
  "--fade-time": `${fadeDuration.value}ms`,
}));
</script>

<template>
  <main class="ar-overlay" :style="styles">
    <div class="ar-pins" :class="{ 'is-visible': visible }">
      <div v-for="pin in pins" :key="pin.id" class="ar-pin" :data-kind="pin.kind"
           :style="pinStyle(pin)">
        <span class="ar-ring" aria-hidden="true"></span>
        <span class="ar-stem" aria-hidden="true"></span>
        <span class="ar-pill">
          <span>{{ pin.label }}</span>
          <span v-if="pin.tag" class="ar-tag">{{ pin.tag }}</span>
        </span>
      </div>
    </div>
    <div class="ar-status" :class="{ 'is-locked': visible }" :style="{ opacity: frame?.opacity ?? 1 }">
      <span class="ar-status-dot" aria-hidden="true"></span>{{ statusText }}
    </div>
  </main>
</template>

<style>
html, body, #app {
  width: 100%;
  height: 100%;
  margin: 0;
  overflow: hidden;
  background: transparent;
  pointer-events: none;
  user-select: none;
}

.ar-overlay, .ar-pins {
  position: absolute;
  inset: 0;
}

.ar-pins {
  opacity: 0;
  transition: opacity var(--fade-time) linear;
}

.ar-pins.is-visible {
  opacity: 1;
}

.ar-pin {
  position: absolute;
}

.ar-ring {
  position: absolute;
  left: 0;
  top: 0;
  width: var(--ring-width);
  height: var(--ring-height);
  transform: translate(-50%, -50%);
  box-sizing: border-box;
  border: 1px solid currentColor;
  border-radius: 50%;
  background: rgb(8 15 20 / 24%);
  box-shadow: 0 0 2px #071013;
}

.ar-pin[data-kind="own_recon"] .ar-ring::after {
  content: "";
  position: absolute;
  inset: 0 24%;
  background: currentColor;
  clip-path: polygon(50% 0, 100% 50%, 50% 100%, 0 50%);
}

.ar-pin[data-kind="own_aa"] .ar-ring::after,
.ar-pin[data-kind="capture_priority"] .ar-ring::after {
  content: "";
  position: absolute;
  inset: -2px -4px;
  border: 1px solid currentColor;
  border-radius: 50%;
}

.ar-pin[data-kind="enemy_recon"] .ar-ring,
.ar-pin[data-kind="enemy_aa"] .ar-ring { border-style: dashed; }

.ar-pin[data-kind="enemy_aa"] .ar-ring {
  border-width: 1.5px;
  background: rgb(26 10 14 / 36%);
  box-shadow: 0 0 3px rgb(7 16 19 / 92%), inset 0 0 2px rgb(7 16 19 / 65%);
}

.ar-pin[data-kind="capture_priority"] .ar-ring::after {
  animation: ar-pulse 1.5s ease-out infinite;
}

@keyframes ar-pulse {
  from { transform: scale(.90); opacity: .50; }
  to { transform: scale(1.12); opacity: 0; }
}

@media (prefers-reduced-motion: reduce) {
  .ar-pin[data-kind="capture_priority"] .ar-ring::after { animation: none; }
  .ar-pins { transition: none; }
}

.ar-stem {
  position: absolute;
  left: -.5px;
  bottom: calc(var(--ring-height) / 2);
  width: 1px;
  height: var(--stem-height);
  background: currentColor;
  box-shadow: 0 0 2px #071013;
}

.ar-pill {
  position: absolute;
  left: 0;
  bottom: calc(var(--ring-height) / 2 + var(--stem-height));
  transform: translateX(-50%);
  display: flex;
  align-items: center;
  justify-content: center;
  gap: var(--tag-gap);
  box-sizing: border-box;
  width: var(--pill-width);
  height: var(--pill-height);
  padding-inline: calc(var(--pill-inset) - 1px);
  border: 1px solid currentColor;
  border-radius: 999px;
  background: rgba(8, 15, 24, 0.74);
  box-shadow: 0 0 2px #071013;
  font: var(--label-font);
  white-space: pre;
}

.ar-tag {
  font: var(--tag-font);
}

.ar-status {
  position: absolute;
  top: 7vh;
  left: 24vw;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 3px 6px;
  border-radius: 999px;
  background: rgba(8, 15, 24, 0.74);
  color: #c4cdcf;
  text-shadow: 0 1px 2px #071013;
  font: var(--tag-font);
  line-height: 12px;
  white-space: nowrap;
}

.ar-status-dot {
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: currentColor;
}

.ar-status.is-locked { color: #70ebaa; }
</style>
