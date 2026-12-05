/** 格式 1 的可选单位状态。每条记录从它的时间起生效，直到下一次更新。 */
export type ValueSample = [time: number, value: number];
export type ComponentLevels = [targeting: number, loading: number, optics: number, mobility: number];
export type ComponentSample = [time: number, ...ComponentLevels];
export const componentNames = ["瞄准", "装填", "光学", "机动"] as const;
export const damageNames = ["正常", "受损", "严重受损"] as const;
export const stressNames = ["镇定", "受压制", "恐慌"] as const;

export interface UnitStatusTrack {
  maxHealth: number | null;
  maxStress: number | null;
  health: ValueSample[];
  stress: ValueSample[];
  components: ComponentSample[];
}

export function latestSample<T extends [number, ...number[]]>(samples: T[], time: number): T | undefined {
  let lo = 0, hi = samples.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (samples[mid][0] <= time) lo = mid + 1;
    else hi = mid;
  }
  return samples[lo - 1];
}

export function statusAt(track: UnitStatusTrack | undefined, foot: boolean, time: number) {
  const health = track && latestSample(track.health, time)?.[1];
  const stress = track && latestSample(track.stress, time)?.[1];
  const components = track && latestSample(track.components, time);
  const ratio = stress != null && track?.maxStress ? stress / track.maxStress : null;
  // 游戏 Buff Config 的 Shocked / Panicked 阈值，徒步单位更容易受到压制。
  const level = ratio === null ? null : ratio >= 0.8 ? 2 : ratio >= (foot ? 0.4 : 0.5) ? 1 : 0;
  return { health, maxHealth: track?.maxHealth, stressRatio: ratio, stressLevel: level, stressImmune: track?.maxStress === 0, components };
}
