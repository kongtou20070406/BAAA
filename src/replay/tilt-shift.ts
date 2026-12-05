import type { Camera, Scene, WebGLRenderer } from "three";
import { EffectComposer } from "three/addons/postprocessing/EffectComposer.js";
import { OutputPass } from "three/addons/postprocessing/OutputPass.js";
import { RenderPass } from "three/addons/postprocessing/RenderPass.js";
import { ShaderPass } from "three/addons/postprocessing/ShaderPass.js";
import { HorizontalTiltShiftShader } from "three/addons/shaders/HorizontalTiltShiftShader.js";
import { VerticalTiltShiftShader } from "three/addons/shaders/VerticalTiltShiftShader.js";

/** 以画面中央为合焦带，上下两端逐渐虚化。屏幕上的单位标签和控件保持清晰。 */
export class TiltShift {
  private composer: EffectComposer;
  private scenePass: RenderPass;
  private horizontal = new ShaderPass(HorizontalTiltShiftShader);
  private vertical = new ShaderPass(VerticalTiltShiftShader);

  constructor(renderer: WebGLRenderer, scene: Scene, camera: Camera) {
    this.composer = new EffectComposer(renderer);
    this.scenePass = new RenderPass(scene, camera);
    this.horizontal.uniforms.r.value = this.vertical.uniforms.r.value = 0.5;
    for (const pass of [this.scenePass, this.horizontal, this.vertical, new OutputPass()]) this.composer.addPass(pass);
  }

  resize(width: number, height: number) { this.composer.setSize(width, height); }
  setPixelRatio(ratio: number) { this.composer.setPixelRatio(ratio); }

  render(camera: Camera, strength: number, width: number, height: number) {
    this.scenePass.camera = camera;
    this.horizontal.uniforms.h.value = 7 * strength / width;
    this.vertical.uniforms.v.value = 7 * strength / height;
    this.composer.render();
  }

  dispose() {
    for (const pass of this.composer.passes) pass.dispose();
    this.composer.dispose();
  }
}
