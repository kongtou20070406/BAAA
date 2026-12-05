import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test, { after } from 'node:test';
import { inflateSync } from 'node:zlib';
import * as THREE from 'three';
import { createServer } from 'vite';

const vite = await createServer({ configFile: false, server: { middlewareMode: true, hmr: false }, appType: 'custom' });
after(() => vite.close());

const { extractBareEarthGrid, extractBuildingGroundRecords } = await vite.ssrLoadModule('/src/replay/maps.ts');
const { heightfieldTerrain, loadBuildingTemplates } = await vite.ssrLoadModule('/src/replay/terrain.ts');
const { perspectiveClipPlanes } = await vite.ssrLoadModule('/src/replay/stage.ts');
const { briefingTheme } = await vite.ssrLoadModule('/src/replay/theme.ts');

/** 纯 Node 解码 8-bit 灰度/RGBA PNG（供真实地图 terrain-classes.png 回归验证使用，不依赖浏览器 Canvas）。 */
function decodePngRedChannel(buf) {
  let pos = 8;
  let width = 0, height = 0, colorType = 0;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const type = buf.subarray(pos + 4, pos + 8).toString('ascii');
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      colorType = data[9];
    } else if (type === 'IDAT') {
      idat.push(data);
    }
    pos += 12 + len;
  }
  const bpp = colorType === 0 ? 1 : colorType === 2 ? 3 : colorType === 6 ? 4 : colorType === 4 ? 2 : 1;
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * bpp;
  const recon = new Uint8Array(height * stride);
  const pixels = new Uint8Array(width * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    const srcOff = y * (stride + 1) + 1;
    const dstOff = y * stride;
    for (let i = 0; i < stride; i++) {
      const x = raw[srcOff + i];
      const a = i >= bpp ? recon[dstOff + i - bpp] : 0;
      const b = y > 0 ? recon[dstOff - stride + i] : 0;
      const c = y > 0 && i >= bpp ? recon[dstOff - stride + i - bpp] : 0;
      let v = x;
      if (filter === 1) v = (x + a) & 0xff;
      else if (filter === 2) v = (x + b) & 0xff;
      else if (filter === 3) v = (x + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) {
        const p = a + b - c;
        const pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
        v = (x + (pa <= pb && pa <= pc ? a : pb <= pc ? b : c)) & 0xff;
      }
      recon[dstOff + i] = v;
    }
    for (let col = 0; col < width; col++) pixels[y * width + col] = recon[dstOff + col * bpp];
  }
  return { pixels, width, height };
}

test('extractBareEarthGrid removes building roof domes while preserving natural hills and harbor quays', () => {
  const cols = 16, rows = 16, step = 30, scale = 0.01;
  const heights = { cols, rows, step, origin: [0, 0], scale };
  const grid = new Int16Array(cols * rows);
  const coverPixels = new Uint8Array(cols * rows);

  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const idx = r * cols + c;
      // 左侧 4 列为 98m 海面（class 5），紧邻 100m 码头与市区；右侧为 115m 天然山丘
      let h = c < 4 ? 98 : c >= 12 ? 115 : 100;
      coverPixels[idx] = c < 4 ? 5 : 1;
      // 市区成片 3×3 建筑屋顶隆起（+18m）
      if (r >= 6 && r <= 8 && c >= 6 && c <= 8) {
        h = 118;
        coverPixels[idx] = 3;
      }
      // 紧邻海面的码头吊车（decor_ 高度 +22m）
      if (r >= 6 && r <= 7 && c === 4) h = 122;
      grid[idx] = Math.round(h / scale);
    }
  }
  const cover = { pixels: coverPixels, width: cols, height: rows, sceneToPixel: [1 / step, 0, 1 / step, 0] };
  const buildings = [
    // 陆地可进建筑提供精确 100.0m 裸地锚点
    { cx: 7 * step, cz: 7 * step, radius: 20, pivotY: 100, rawBase: 99.6, rawTop: 118, enterable: true },
    // 码头吊车（不可进，不得作为锚点）
    { cx: 4 * step, cz: 6 * step, radius: 18, pivotY: 122, rawBase: 100, rawTop: 122, enterable: false },
    // 异常低原点或海上船体（应被忽略，不得拉低地形）
    { cx: 6 * step, cz: 6 * step, radius: 15, pivotY: 80, rawBase: 99, rawTop: 112, enterable: true },
    { cx: 2 * step, cz: 6 * step, radius: 25, pivotY: 85, rawBase: 85, rawTop: 112, enterable: true },
  ];

  const { heights: dtm, seaMask } = extractBareEarthGrid(heights, grid, cover, buildings);
  assert.equal(seaMask[2 * cols + 1], 1);
  assert.equal(seaMask[7 * cols + 14], 0);
  // 市区中心与屋顶污染区恢复到 100m 裸地
  assert.ok(Math.abs(dtm[7 * cols + 7] - 100) < 0.01, `building center ${dtm[7 * cols + 7]}`);
  assert.ok(Math.abs(dtm[6 * cols + 6] - 100) < 0.5, `downtown ${dtm[6 * cols + 6]}`);
  // 紧邻海面的码头维持 ~100m，未被 98m 海面拉塌
  assert.ok(dtm[6 * cols + 4] > 99.5 && dtm[6 * cols + 4] <= 100.5, `harbor quay ${dtm[6 * cols + 4]}`);
  // 海面与天然山丘零失真
  assert.equal(dtm[2 * cols + 1], 98);
  assert.equal(dtm[7 * cols + 14], 115);
  // 无掩码和建筑数据时仍可执行兜底去尖峰而不抛错
  const { heights: fallback } = extractBareEarthGrid(heights, grid, null, []);
  assert.equal(fallback.length, cols * rows);
});

test('extractBareEarthGrid flattens real Baltiisk DSM roof domes without distorting natural dunes', async () => {
  const dir = new URL('../public/replay-maps/baltiisk/', import.meta.url);
  const [infoRaw, heightsBuf, coverMetaRaw, coverPngBuf, bldgBuf] = await Promise.all([
    readFile(new URL('map.json', dir), 'utf8'),
    readFile(new URL('terrain-heights.bin', dir)),
    readFile(new URL('terrain-classes.json', dir), 'utf8'),
    readFile(new URL('terrain-classes.png', dir)),
    readFile(new URL('buildings.glb', dir)),
  ]);
  const info = JSON.parse(infoRaw);
  const coverMeta = JSON.parse(coverMetaRaw);
  const { pixels, width, height } = decodePngRedChannel(coverPngBuf);
  const rawGrid = new Int16Array(heightsBuf.buffer, heightsBuf.byteOffset, heightsBuf.byteLength / 2);
  const templates = await loadBuildingTemplates(bldgBuf.buffer.slice(bldgBuf.byteOffset, bldgBuf.byteOffset + bldgBuf.byteLength));
  const records = extractBuildingGroundRecords(templates);

  const { heights: dtm } = extractBareEarthGrid(info.heights, rawGrid, { pixels, width, height, sceneToPixel: coverMeta.sceneToPixel }, records);
  const { cols, rows, step, origin: [ox, oz], scale } = info.heights;
  const sample = (arr, x, z, s = 1) => {
    const c = Math.max(0, Math.min(cols - 1, Math.round((x - ox) / step)));
    const r = Math.max(0, Math.min(rows - 1, Math.round((z - oz) / step)));
    return arr[r * cols + c] * s;
  };
  let maxDrop = 0;
  for (let i = 0; i < dtm.length; i++) {
    const rawH = rawGrid[i] * scale;
    assert.ok(dtm[i] <= rawH + 1e-4, 'bare-earth DTM never exceeds raw DSM');
    if (rawH - dtm[i] > maxDrop) maxDrop = rawH - dtm[i];
  }
  // 真实港口吊车/高层建筑屋顶隆起被大幅消除（>15m）
  assert.ok(maxDrop > 15, `expected roof dome drop > 15m, got ${maxDrop}`);
  // Delta 与 Echo 南侧真实沙丘（>= 117m）保持完全不变
  const deltaRaw = sample(rawGrid, 5730, -4260, scale);
  const deltaDtm = sample(dtm, 5730, -4260, 1);
  assert.ok(deltaRaw >= 117, `expected Delta dune >= 117m, got ${deltaRaw}`);
  assert.ok(Math.abs(deltaDtm - deltaRaw) < 0.05, `Delta dune preserved: raw=${deltaRaw}, dtm=${deltaDtm}`);
  const echoHillRaw = sample(rawGrid, 5550, -5910, scale);
  const echoHillDtm = sample(dtm, 5550, -5910, 1);
  assert.ok(echoHillRaw >= 117, `expected Echo south hill >= 117m, got ${echoHillRaw}`);
  assert.ok(Math.abs(echoHillDtm - echoHillRaw) < 0.05, `Echo hill preserved: raw=${echoHillRaw}, dtm=${echoHillDtm}`);
  // 港口码头吊车隆起（>125m）被削平至 ~100m 码头面，且未被相邻 98m 海面拉塌
  const quayRaw = sample(rawGrid, 4590, -3600, scale);
  const quayDtm = sample(dtm, 4590, -3600, 1);
  assert.ok(quayRaw > 125, `expected raw harbor crane > 125m, got ${quayRaw}`);
  assert.ok(quayDtm >= 99.3 && quayDtm <= 100.2, `expected bare-earth harbor quay in 99.3..100.2m, got ${quayDtm}`);
});

test('heightfieldTerrain culls off-map building instances and skips completely out-of-bounds templates', () => {
  const bounds = { xmin: 0, xmax: 1000, zmin: -1000, zmax: 0 };
  const light = {
    uSun: { value: new THREE.Vector3(1, 2, 1).normalize() },
    uAmbient: { value: 0.5 },
    uFogColor: { value: new THREE.Color('#09111b') },
    uFogNear: { value: 1000 },
    uFogFar: { value: 10000 },
  };
  const map = new THREE.DataTexture(new Uint8Array(16), 2, 2);
  const boxA = new THREE.BoxGeometry(20, 12, 20);
  const boxB = new THREE.BoxGeometry(10, 10, 10);
  const at = (x, z) => new THREE.Matrix4().makeTranslation(x, 100, z);
  const terrain = heightfieldTerrain(light, briefingTheme, {
    bounds,
    segments: 8,
    heightAt: () => 100,
    map,
    templates: [
      // 2 个在地图内，2 个在地图边界外
      { geometry: boxA, matrices: [at(200, -300), at(800, -700), at(-250, -300), at(1250, -700)], enterable: true },
      // 全部在地图外的模板：整个 InstancedMesh 批次跳过
      { geometry: boxB, matrices: [at(-400, -500), at(1500, 200)], enterable: true },
    ],
  });
  assert.equal(terrain.buildings, 2);
  const instanced = [];
  terrain.root.traverse(obj => { if (obj instanceof THREE.InstancedMesh) instanced.push(obj); });
  assert.equal(instanced.length, 1, 'all-off-map template should not create a draw call');
  assert.equal(instanced[0].count, 2);
  terrain.dispose();
  boxA.dispose();
  boxB.dispose();
});

test('perspectiveClipPlanes tightens near plane proportionally while keeping safe far range', () => {
  const close = perspectiveClipPlanes(150);
  assert.equal(close.near, 2);
  assert.ok(close.far >= 60000);

  const mid = perspectiveClipPlanes(2000);
  assert.equal(mid.near, 20);
  assert.ok(mid.far >= 60000);

  const wide = perspectiveClipPlanes(15000);
  assert.equal(wide.near, 80);
  assert.equal(wide.far, 15000 * 6 + 40000);
});
