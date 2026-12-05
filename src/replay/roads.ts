import { BufferAttribute, BufferGeometry } from "three";

import type { Bounds } from "./terrain";

/** Native road triangles, cut along the terrain grid offline. Positions are north-up
 * XZ pairs over the map bounds, quantized to 16 bits (14 cm on a 9 km map). */
export async function roadGeometry(buffer: ArrayBuffer, bounds: Bounds, surfaceHeight: (x: number, z: number) => number) {
  // Some hosts apply Content-Encoding: gzip to .gz files, in which case fetch already inflated it.
  const bytes = new Uint8Array(buffer);
  if (bytes[0] === 0x1f && bytes[1] === 0x8b) {
    const stream = new Blob([buffer]).stream().pipeThrough(new DecompressionStream("gzip"));
    buffer = await new Response(stream).arrayBuffer();
  }
  const header = new DataView(buffer);
  const count = header.getUint32(0, true), indices = header.getUint32(4, true);
  const indexBytes = count <= 65536 ? 2 : 4;
  if (!count || !indices || indices % 3 || buffer.byteLength !== 8 + 4 * count + indices * indexBytes) {
    throw new Error("道路几何数据不完整");
  }
  const xz = new Uint16Array(buffer, 8, 2 * count);
  const positions = new Float32Array(count * 3), uv = new Float32Array(count * 2);
  for (let i = 0; i < count; i++) {
    const u = xz[i * 2] / 65535, v = xz[i * 2 + 1] / 65535;
    const x = bounds.xmin + u * (bounds.xmax - bounds.xmin);
    const z = bounds.zmin + v * (bounds.zmax - bounds.zmin);
    positions.set([x, surfaceHeight(x, z), z], i * 3);
    uv.set([u, 1 - v], i * 2);
  }
  const indexOffset = 8 + 4 * count;
  const index = indexBytes === 2 ? new Uint16Array(buffer, indexOffset, indices)
    : new Uint32Array(buffer, indexOffset, indices);
  const geo = new BufferGeometry();
  geo.setAttribute("position", new BufferAttribute(positions, 3));
  geo.setAttribute("uv", new BufferAttribute(uv, 2));
  geo.setIndex(new BufferAttribute(index, 1));
  return geo;
}
