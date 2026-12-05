// 射弹：每种一组实例，白色弹体加发亮的弹头或尾焰，模型尺寸按屏幕像素换算。
// 枪弹没有模型，只画一小段曳光；导弹的位置来自回放实体，其余由开火记录推算（scene.ts）。

import {
  DynamicDrawUsage,
  InstancedMesh,
  Matrix4,
  Quaternion,
  Vector3,
  type Scene,
} from "three";

import { projectileMaterial, type LightUniforms } from "./materials";
import { modelScale, projectileModelKinds, unitModel, type ProjectileKind } from "./models";
import type { ReplayTheme } from "./theme";

type ModelledKind = (typeof projectileModelKinds)[number];

/**
 * 各种射弹的尾迹：时长（秒）、相对单位尾迹的宽度、亮度增益，以及开火短闪的大小。
 * 尾迹是叠加混合，增益过 1 的暖色会冲成黄白：有色的弹种增益压在 0.6 左右，只让白色的导弹和炮弹发白。
 */
export const projectileStyle: Record<ProjectileKind, { trailSeconds: number; width: number; gain: number; flash: number }> = {
  missile: { trailSeconds: 1.6, width: 0.7, gain: 0.9, flash: 1.2 },
  bomb: { trailSeconds: 0.8, width: 0.6, gain: 0.6, flash: 0 },
  indirect: { trailSeconds: 1.4, width: 0.7, gain: 0.6, flash: 1.6 },
  rocket: { trailSeconds: 0.5, width: 0.65, gain: 0.65, flash: 1 },
  shell: { trailSeconds: 0.14, width: 0.4, gain: 1.6, flash: 0.9 },
  bullet: { trailSeconds: 0.07, width: 0.22, gain: 0.9, flash: 0.45 },
};

const FORWARD = new Vector3(0, 0, 1);

interface Batch { mesh: InstancedMesh; material: ReturnType<typeof projectileMaterial>; count: number }

export class ProjectileLayer {
  private batches = new Map<ModelledKind, Batch>();
  private matrix = new Matrix4();
  private quat = new Quaternion();
  private scale = new Vector3();
  private dir = new Vector3();
  private worldPerPixel = 1;
  private counts: Record<ProjectileKind, number> = { missile: 0, bomb: 0, indirect: 0, rocket: 0, shell: 0, bullet: 0 };

  constructor(scene: Scene, light: LightUniforms, theme: ReplayTheme, capacity = 1024) {
    for (const kind of projectileModelKinds) {
      const material = projectileMaterial(light, theme, kind);
      // 必须 clone 几何体，避免销毁当前查看器时误释放 models.ts 模块级共享缓存
      const mesh = new InstancedMesh(unitModel(kind).geometry.clone(), material.material, capacity);
      mesh.instanceMatrix.setUsage(DynamicDrawUsage);
      mesh.frustumCulled = false;
      mesh.renderOrder = 4;
      mesh.count = 0;
      scene.add(mesh);
      this.batches.set(kind, { mesh, material, count: 0 });
    }
  }

  begin(worldPerPixel: number) {
    this.worldPerPixel = worldPerPixel;
    for (const b of this.batches.values()) b.count = 0;
    for (const k of Object.keys(this.counts) as ProjectileKind[]) this.counts[k] = 0;
  }

  /** 一枚飞行中的射弹；direction 为飞行方向。枪弹只计数。 */
  add(kind: ProjectileKind, position: Vector3, direction: Vector3) {
    this.counts[kind]++;
    if (kind === "bullet") return;
    const b = this.batches.get(kind)!;
    if (b.count >= b.mesh.instanceMatrix.count) return;
    this.quat.setFromUnitVectors(FORWARD, direction.lengthSq() > 1e-8 ? this.dir.copy(direction).normalize() : FORWARD);
    this.matrix.compose(position, this.quat, this.scale.setScalar(1));
    b.mesh.setMatrixAt(b.count++, this.matrix);
  }

  end() {
    for (const [kind, b] of this.batches) {
      b.material.setScale(modelScale(unitModel(kind), this.worldPerPixel));
      b.mesh.count = b.count;
      b.mesh.visible = b.count > 0;
      if (b.count) {
        b.mesh.instanceMatrix.clearUpdateRanges();
        b.mesh.instanceMatrix.addUpdateRange(0, b.count * 16);
        b.mesh.instanceMatrix.needsUpdate = true;
      }
    }
  }

  get stats() { return { ...this.counts }; }

  setTheme(theme: ReplayTheme) {
    for (const b of this.batches.values()) b.material.setTheme(theme);
  }

  dispose() {
    for (const b of this.batches.values()) {
      b.mesh.removeFromParent();
      b.mesh.geometry.dispose();
      b.mesh.dispose();
      b.material.material.dispose();
    }
    this.batches.clear();
  }
}
