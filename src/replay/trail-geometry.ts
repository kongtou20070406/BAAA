import { Box3, Mesh, MeshBasicMaterial, PlaneGeometry, SRGBColorSpace, TextureLoader, Vector3 } from "three";
import { LineMaterial } from "three/addons/lines/LineMaterial.js";
import { LineSegments2 } from "three/addons/lines/LineSegments2.js";
import { LineSegmentsGeometry } from "three/addons/lines/LineSegmentsGeometry.js";
import { flightAt, sampleTrack, shotFlight, type ReplayScene, type SceneUnit } from "./scene";
import type { ReplayStage } from "./stage";
import type { ReplayViewer } from "./viewer";
import { teamComposite } from "./trail-composite";

type Surface = NonNullable<ReturnType<ReplayViewer["surfaceSnapshot"]>>;
const ammoColor = "#d8c28f";
export { ammoColor };

export function buildTrails(stage: ReplayStage, scene: ReplayScene, surface: Surface) {
  const { bounds, height, minimap } = surface;
  const extent = new Box3();
  const point = new Vector3();
  const lines: LineSegments2[] = [];
  function line(data: number[], color: string, order: number) {
    const geometry = new LineSegmentsGeometry();
    geometry.setPositions(data);
    const material = new LineMaterial({ color, linewidth: order === 1 ? 0.8 : 1.45, transparent: true, depthWrite: false });
    if (order === 1 || order === 2) {
      // 在同一条线内画出实芯和渐隐光晕，沿用玩家色、透明度及圆形端点。
      material.linewidth *= 3;
      material.fragmentShader = material.fragmentShader.replace("#include <color_fragment>", `
        #include <color_fragment>
        float radius = length(vec2(vUv.x, max(abs(vUv.y) - 1.0, 0.0)));
        float core = 1.0 - smoothstep(0.22, 0.42, radius);
        float halo = 0.22 * (1.0 - smoothstep(0.28, 1.0, radius));
        alpha *= mix(halo, 1.0, core);
      `);
    }
    const object = new LineSegments2(geometry, material);
    object.renderOrder = order;
    stage.scene.add(object);
    lines.push(object);
    return object;
  }

  const width = bounds.xmax - bounds.xmin, depth = bounds.zmax - bounds.zmin;
  const ground = new PlaneGeometry(width, depth, 128, 128).rotateX(-Math.PI / 2)
    .translate(bounds.xmin + width / 2, 0, bounds.zmin + depth / 2);
  const vertices = ground.attributes.position;
  for (let i = 0; i < vertices.count; i++) {
    vertices.setY(i, height(vertices.getX(i), vertices.getZ(i)));
  }
  const groundMaterial = new MeshBasicMaterial({ color: minimap ? "#849197" : "#29353c", polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 2 });
  const groundMesh = new Mesh(ground, groundMaterial);
  groundMesh.layers.enable(1); groundMesh.layers.enable(2);
  stage.scene.add(groundMesh);
  extent.expandByPoint(point.set(bounds.xmin, 0, bounds.zmin));
  extent.expandByPoint(point.set(bounds.xmax, 0, bounds.zmax));
  let closed = false;
  async function loadMinimap(url: string) {
    let texture;
    try {
      texture = await new TextureLoader().loadAsync(url);
    } catch {
      return false;
    }
    if (closed) {
      texture.dispose();
      return false;
    }
    texture.colorSpace = SRGBColorSpace;
    groundMaterial.map = texture;
    groundMaterial.needsUpdate = true;
    stage.invalidate();
    return true;
  }

  const byPlayer = new Map<number, number[]>();
  function appendTrack(data: number[], track: Float32Array, end: number, unit?: SceneUnit) {
    const breaks = new Set(unit?.breaks.map(Math.fround));
    const stop = Math.min(end, scene.duration);
    const position = (i: number) => {
      const x = track[i + 1], z = track[i + 3];
      return point.set(x, unit && !unit.air ? height(x, z) + 2 : track[i + 2], z);
    };
    for (let i = 4; i < track.length && track[i - 4] < stop; i += 4) {
      if (breaks.has(track[i]) || unit?.carried.some(([a, b]) => track[i - 4] < b && track[i] > a)) continue;
      const a = position(i - 4);
      const ax = a.x, ay = a.y, az = a.z;
      const b = position(i);
      if (ax === b.x && ay === b.y && az === b.z) continue;
      if (track[i] > stop) b.lerp({ x: ax, y: ay, z: az }, (track[i] - stop) / (track[i] - track[i - 4]));
      data.push(ax, ay, az, b.x, b.y, b.z);
      extent.expandByPoint(b);
      extent.expandByPoint(point.set(ax, ay, az));
    }
  }
  for (const unit of scene.units) {
    let data = byPlayer.get(unit.player);
    if (!data) { data = []; byPlayer.set(unit.player, data); }
    appendTrack(data, unit.track, Math.min(unit.end ?? Infinity, unit.death ?? Infinity), unit);
  }
  const units = [...byPlayer].map(([player, data]) => ({ player, object: line(data, "#adbcc6", 2) }));
  const teams = new Map(scene.players.map(p => [p.id, p.team]));
  for (const { player, object } of units) object.layers.set(teams.get(player) === "bravo" ? 2 : 1);
  const composite = teamComposite(stage, groundMaterial);
  const rounds: number[] = [];
  for (const missile of scene.missiles) appendTrack(rounds, missile.track, missile.end);
  const missiles = line(rounds, ammoColor, 1);
  const shots: number[] = [];
  for (const shot of scene.shots) {
    const flight = shotFlight(scene, shot, (unit, t, out) => {
      if (!sampleTrack(unit.track, t, out)) return false;
      if (!unit.air) out.y = height(out.x, out.z);
      return true;
    }, height);
    if (!flight) continue;
    let { x, y, z } = flight.from;
    const steps = flight.apex || flight.drop ? 20 : 1;
    for (let i = 1; i <= steps; i++) {
      flightAt(flight, i / steps, point);
      shots.push(x, y, z, point.x, point.y, point.z);
      extent.expandByPoint(point);
      ({ x, y, z } = point);
    }
  }
  const fire = line(shots, ammoColor, 1);
  const outlines: number[] = [];
  const labels = scene.zones.filter(zone => zone.outline.length >= 3).map(zone => {
    const center = new Vector3();
    zone.outline.forEach(([x, z], i) => {
      const [nx, nz] = zone.outline[(i + 1) % zone.outline.length];
      outlines.push(x, height(x, z) + 4, z, nx, height(nx, nz) + 4, nz);
      center.add(point.set(x, height(x, z) + 6, z));
    });
    return { name: zone.name, center: center.divideScalar(zone.outline.length) };
  });
  const zones = line(outlines, "#dce3e5", 3);
  zones.material.opacity = 0.8;
  return {
    extent, units, missiles, fire, zones, labels, composite,
    minimapReady: minimap ? loadMinimap(minimap) : Promise.resolve(false),
    dispose() {
      closed = true;
      composite.dispose();
      for (const item of lines) { item.geometry.dispose(); item.material.dispose(); }
      ground.dispose(); groundMaterial.map?.dispose(); groundMaterial.dispose();
    },
  };
}
