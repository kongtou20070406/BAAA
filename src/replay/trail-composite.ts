import { Color, Mesh, PlaneGeometry, ShaderMaterial, Vector2, WebGLRenderTarget } from "three";
import type { MeshBasicMaterial } from "three";
import type { ReplayStage } from "./stage";

// 每队先在透明底上累积覆盖率。最后按各队的覆盖率混色，队内再密集也只有一票。
export function teamComposite(stage: ReplayStage, ground: MeshBasicMaterial) {
  const renderer = stage.renderer;
  const targets = [new WebGLRenderTarget(), new WebGLRenderTarget()];
  const material = new ShaderMaterial({
    uniforms: { alphaTeam: { value: targets[0].texture }, bravoTeam: { value: targets[1].texture } },
    transparent: true, depthTest: false, depthWrite: false,
    vertexShader: `
      varying vec2 screenUv;
      void main() { screenUv = uv; gl_Position = vec4(position.xy, 0., 1.); }
    `,
    fragmentShader: `
      uniform sampler2D alphaTeam, bravoTeam;
      varying vec2 screenUv;
      void main() {
        vec4 a = texture2D(alphaTeam, screenUv), b = texture2D(bravoTeam, screenUv);
        float coverage = a.a + b.a;
        if (coverage == 0.) discard;
        // 目标纹理中的 RGB 已乘覆盖率。平方根保留稀疏一侧穿过密集路线的颜色。
        float wa = sqrt(a.a), wb = sqrt(b.a);
        vec3 color = (a.rgb / max(wa, 0.001) + b.rgb / max(wb, 0.001)) / (wa + wb);
        gl_FragColor = vec4(color, coverage - a.a * b.a);
        #include <colorspace_fragment>
      }
    `,
  });
  const quad = new Mesh(new PlaneGeometry(2, 2), material);
  quad.frustumCulled = false;
  quad.renderOrder = 2;
  stage.scene.add(quad);
  const size = new Vector2(), clear = new Color();
  return {
    render() {
      const camera = stage.camera, mask = camera.layers.mask;
      const oldTarget = renderer.getRenderTarget(), alpha = renderer.getClearAlpha();
      renderer.getClearColor(clear);
      renderer.getDrawingBufferSize(size);
      try {
        renderer.setClearColor(0, 0);
        ground.colorWrite = false;
        targets.forEach((target, i) => {
          target.setSize(size.x, size.y);
          camera.layers.set(i + 1);
          renderer.setRenderTarget(target);
          renderer.render(stage.scene, camera);
        });
      } finally {
        ground.colorWrite = true;
        camera.layers.mask = mask;
        renderer.setRenderTarget(oldTarget);
        renderer.setClearColor(clear, alpha);
      }
    },
    dispose() {
      quad.removeFromParent(); quad.geometry.dispose(); material.dispose();
      for (const target of targets) target.dispose();
    },
  };
}
