// 目标区：沿真实轮廓贴地的一圈亮边，外加向上衰减的透明光幕。中立为白色，占领后换成阵营色。
// 区域名和归属是两个字段：名为 Alpha 的目标区可以被 Bravo 占领。
// 几何写法取自 BriefingAtlas-Replay 设计预览的 terrain.js（objectiveRim），颜色改为 uniform，换归属不重建网格。

import {
  AdditiveBlending,
  BufferGeometry,
  Color,
  DoubleSide,
  Float32BufferAttribute,
  Group,
  Line,
  LineBasicMaterial,
  Mesh,
  ShaderMaterial,
  Vector2,
  Vector3,
  type Scene,
} from "three";

import type { ReplayTheme } from "./theme";

export type ZoneOwner = "neutral" | "alpha" | "bravo";

export interface ZoneShape {
  id: number;
  name: string;
  /** 世界坐标 (x, z) 的闭合轮廓。 */
  outline: [number, number][];
}

interface ZoneEntry { shape: ZoneShape; group: Group; color: Color; owner: ZoneOwner; anchor: Vector3 }

const rimMaterial = (color: Color) => new ShaderMaterial({
  uniforms: { uColor: { value: color } },
  vertexShader: /* glsl */ `
    attribute vec2 glow;
    varying vec2 vGlow;
    void main() { vGlow = glow; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`,
  fragmentShader: /* glsl */ `
    uniform vec3 uColor;
    varying vec2 vGlow;
    void main() {
      gl_FragColor = vec4(uColor * vGlow.x, vGlow.y);
      #include <colorspace_fragment>
    }`,
  transparent: true,
  depthWrite: false,
  side: DoubleSide,
  blending: AdditiveBlending,
});

function rim(points: Vector3[], color: Color, halfWidth: number, curtain: number) {
  const pos: number[] = [], glow: number[] = [], index: number[] = [];
  const incoming = new Vector2(), outgoing = new Vector2(), normal = new Vector2(), perp = new Vector2();
  const vertex = (x: number, y: number, z: number, intensity: number, alpha: number) => { pos.push(x, y, z); glow.push(intensity, alpha); };
  for (let i = 0; i < points.length; i++) {
    const p = points[i], before = points[(i + points.length - 1) % points.length], after = points[(i + 1) % points.length];
    incoming.set(p.x - before.x, p.z - before.z).normalize();
    outgoing.set(after.x - p.x, after.z - p.z).normalize();
    normal.set(-incoming.y - outgoing.y, incoming.x + outgoing.x).normalize();
    const miter = halfWidth / Math.max(0.45, normal.dot(perp.set(-outgoing.y, outgoing.x)));
    const dx = normal.x * miter, dz = normal.y * miter;
    // 顶面亮边（俯视可读）、短侧壁、向上衰减的光幕
    vertex(p.x - dx, p.y + 3, p.z - dz, 1.25, 0.8);
    vertex(p.x + dx, p.y + 3, p.z + dz, 1.25, 0.8);
    vertex(p.x + dx, p.y - 1.5, p.z + dz, 0.85, 0.7);
    vertex(p.x, p.y + 3, p.z, 1.3, 0.36);
    vertex(p.x, p.y + 3 + curtain * 0.35, p.z, 0.95, 0.15);
    vertex(p.x, p.y + 3 + curtain, p.z, 0.5, 0);
    const a = i * 6, b = ((i + 1) % points.length) * 6;
    for (const [lo, hi] of [[0, 1], [1, 2], [3, 4], [4, 5]]) index.push(a + lo, b + lo, b + hi, a + lo, b + hi, a + hi);
  }
  const g = new BufferGeometry();
  g.setAttribute("position", new Float32BufferAttribute(pos, 3));
  g.setAttribute("glow", new Float32BufferAttribute(glow, 2));
  g.setIndex(index);
  const mesh = new Mesh(g, rimMaterial(color));
  mesh.renderOrder = 2;
  const top = new Line(
    new BufferGeometry().setFromPoints([...points, points[0]].map(p => new Vector3(p.x, p.y + 3.2, p.z))),
    new LineBasicMaterial({ color, transparent: true, opacity: 0.85 }),
  );
  return [mesh, top];
}

export class ObjectiveLayer {
  private zones = new Map<number, ZoneEntry>();
  private theme: ReplayTheme;

  constructor(private scene: Scene, theme: ReplayTheme) { this.theme = theme; }

  /** 按地形高度沿轮廓加密取点后建网格。halfWidth 为亮边半宽（世界单位）。 */
  build(shapes: ZoneShape[], height: (x: number, z: number) => number, halfWidth = 2.8, curtain = 34) {
    this.clear();
    for (const shape of shapes) {
      const pts: Vector3[] = [];
      shape.outline.forEach(([x, z], i) => {
        const [bx, bz] = shape.outline[(i + 1) % shape.outline.length];
        const n = Math.max(1, Math.ceil(Math.hypot(bx - x, bz - z) / 40));
        for (let j = 0; j < n; j++) {
          const px = x + (bx - x) * j / n, pz = z + (bz - z) * j / n;
          pts.push(new Vector3(px, height(px, pz) + 2, pz));
        }
      });
      const color = new Color(this.theme.objective.neutral);
      const group = new Group();
      group.add(...rim(pts, color, halfWidth, curtain));
      this.scene.add(group);
      const cx = shape.outline.reduce((s, p) => s + p[0], 0) / shape.outline.length;
      const cz = shape.outline.reduce((s, p) => s + p[1], 0) / shape.outline.length;
      this.zones.set(shape.id, { shape, group, color, owner: "neutral", anchor: new Vector3(cx, height(cx, cz) + 8, cz) });
    }
  }

  setOwner(id: number, owner: ZoneOwner) {
    const z = this.zones.get(id);
    if (!z || z.owner === owner) return;
    z.owner = owner;
    this.paint(z);
  }

  private paint(z: ZoneEntry) {
    z.color.set(this.theme.objective[z.owner]);
    z.group.traverse(o => { if (o instanceof Line) (o.material as LineBasicMaterial).color.copy(z.color); });
  }

  ownerColor(owner: ZoneOwner) { return this.theme.objective[owner]; }

  entries() { return [...this.zones.values()].map(z => ({ id: z.shape.id, name: z.shape.name, owner: z.owner, anchor: z.anchor })); }

  setTheme(theme: ReplayTheme) {
    this.theme = theme;
    for (const z of this.zones.values()) this.paint(z);
  }

  clear() {
    for (const z of this.zones.values()) {
      this.scene.remove(z.group);
      z.group.traverse(o => { if (o instanceof Mesh || o instanceof Line) { o.geometry.dispose(); (o.material as ShaderMaterial).dispose(); } });
    }
    this.zones.clear();
  }
}
