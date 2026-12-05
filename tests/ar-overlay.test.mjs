import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import ts from "typescript";

const source = await readFile(new URL("../src/ar/ar-layout.ts", import.meta.url), "utf8");
const compiled = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
}).outputText;
const { layoutArPins, measureArPill, parseArFrame, PIN_COLORS, STEM_HEIGHT, LABEL_FONT, TAG_FONT } = await import(
  `data:text/javascript;base64,${Buffer.from(compiled).toString("base64")}`
);

const pin = (id, u, v, details = {}) => ({
  id, kind: "own_recon", label: "友方", priority: 0, u, v, depth: 1500, scale: 1, ...details,
});
const nativeFrame = (pins, details = {}) => ({
  locked: true, phase: 2, opacity: .8, overlayOpen: false, pins, ...details,
});
const place = (pins, width = 1000, measure = () => 40) =>
  layoutArPins(parseArFrame(nativeFrame(pins)), width, 600, measure);
const ids = (pins) => pins.map(({ id }) => id);

test("HUD and viewport checks include the pill and ring beyond the anchor", () => {
  const clear = pin("clear", .50, .30);
  assert.deepEqual(ids(place([
    clear,
    pin("pill-enters-top-hud", .15, .17, { priority: 99 }),
    pin("ring-enters-bottom-left", .20, .76),
    pin("pill-outside-window", .018, .40),
    pin("inside-bottom-hud", .85, .90),
    pin("ring-enters-bottom-hud", .65, .875),
  ])), ["clear"]);
  const [{ y, pill, ringHeight }] = place([clear]);
  assert.equal(y - ringHeight / 2 - pill.bottom, STEM_HEIGHT);
});

test("priority wins regardless of input order and NMS uses 68 CSS pixels after resize", () => {
  const low = pin("low", .40, .46, { depth: 600 });
  const high = pin("high", .466, .46, { priority: 3, depth: 4000 });
  for (const input of [[low, high], [high, low]]) {
    assert.deepEqual(ids(place(input)), ["high"]);
    assert.deepEqual(ids(place(input, 1100)), ["high", "low"]);
  }
});

test("actual label overlap suppresses pins beyond the radius, while separated rows survive", () => {
  const winner = pin("winner", .40, .46, { kind: "capture_priority", priority: 5, tag: "路网咽喉" });
  const far = pin("far", .53, .46);
  const labelWidths = ({ tag }) => tag ? 200 : 90;
  assert.deepEqual(ids(place([far, winner], 1000, labelWidths)), ["winner"]);
  assert.deepEqual(ids(place([{ ...far, v: .50 }, winner], 1000, labelWidths)), ["winner", "far"]);
});

test("priority ties prefer nearer depth then stable IDs and discard duplicate IDs", () => {
  assert.deepEqual(ids(place([
    pin("deep", .47, .5, { depth: 4000 }),
    pin("near-z", .465, .5),
    pin("near-a", .46, .5),
    pin("near-a", .70, .5),
  ])), ["near-a"]);
});

test("native frames use numeric phases and overlayOpen only adds the briefing exclusion", () => {
  const pins = [
    pin("clear", .45, .4),
    pin("inside-briefing", .87, .35, { kind: "enemy_aa" }),
    pin("label-enters-briefing", .77, .51, { kind: "capture_priority" }),
    pin("below-briefing", .87, .65, { kind: "own_aa" }),
  ];
  for (const [overlayOpen, expected] of [
    [false, ["below-briefing", "clear", "inside-briefing", "label-enters-briefing"]],
    [true, ["below-briefing", "clear"]],
  ]) {
    const payload = parseArFrame(nativeFrame(pins, { overlayOpen }));
    assert.equal(payload.phase, 2);
    assert.deepEqual(ids(layoutArPins(payload, 1000, 600, () => 40)), expected);
    assert.deepEqual(layoutArPins({ ...payload, locked: false }, 1000, 600, () => 40), []);
  }
  for (const phase of [1, 2, 3]) assert.equal(parseArFrame(nativeFrame([], { phase })).phase, phase);
  for (const phase of ["2", 0, 4, NaN]) assert.equal(parseArFrame(nativeFrame([], { phase })), null);
});

test("frames retain literal copy, accept only native kinds and discard nonfinite pins", () => {
  const good = pin("good", .50, .5, { kind: "enemy_recon", label: "敌方·侦察", tag: "反斜面", scale: .75 });
  const frame = nativeFrame([
    good, pin("nan", NaN, .5), pin("outside", 1.1, .5), pin("infinite", .5, .5, { scale: Infinity }),
    pin("unknown", .6, .5, { kind: "unknown" }),
  ], { opacity: 5 });
  const sanitized = parseArFrame(frame);
  assert.deepEqual(sanitized, { ...frame, opacity: 1, pins: [{ ...good, tag: null }] });
  assert.equal(parseArFrame({ ...frame, opacity: NaN }), null);
});

test("world-space depths span the opacity range even when projection scale has clamped", () => {
  const depths = [300, 600, 1800, 4000, 6500, 8000];
  const projected = depths.map((depth, index) => pin(String(depth), .2 + .12 * index, .5, {
    depth, scale: Math.max(.68, Math.min(1.18, Math.sqrt(1500 / depth))),
  }));
  const alphas = place(projected).map(({ alpha }) => alpha / .8);
  assert.ok(Math.abs(alphas[0] - .88) < 1e-12);
  assert.ok(alphas[1] > .87 && alphas[1] < alphas[0]);
  assert.ok(alphas[2] > .82 && alphas[2] < .84);
  assert.ok(alphas[3] > .60 && alphas[3] < .62);
  assert.ok(Math.abs(alphas[4] - .45) < 1e-12);
  assert.deepEqual(alphas.slice(4), [alphas[4], alphas[4]]);
});

test("the native palette is exact and only capture chips reserve tag width", () => {
  assert.deepEqual(PIN_COLORS, {
    own_recon: "#38E8C6", own_aa: "#5BB8FF", enemy_recon: "#FFB03B",
    enemy_aa: "#FF5A5F", capture_priority: "#FFD659",
  });
  const capture = pin("capture", .7, .5, { kind: "capture_priority", label: "优先占点", tag: "高地" });
  const ordinary = pin("ordinary", .3, .5, { label: "优先占点", tag: "高地" });
  const measure = (entry) => measureArPill(entry, (text, font) => {
    if (text === "高地") {
      assert.equal(font, TAG_FONT);
      return 19.5;
    }
    assert.equal(font, LABEL_FONT);
    return 48;
  });
  const [tagged, plain] = place([ordinary, capture], 1000, measure);
  assert.equal(tagged.tag, "高地");
  assert.equal(tagged.pill.right - tagged.pill.left, 87);
  assert.equal(plain.tag, null);
  assert.equal(plain.pill.right - plain.pill.left, 62);
});
