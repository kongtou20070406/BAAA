// 单位轨迹的整理：去掉位置没变的重复采样，把间隔较长的两次位置更新直接连成直线，只在真正的瞬移处截断。
//
// 回放流里单位的位置大约每秒更新一次，中间夹着不少位置没变的采样（同一条消息只更新了别的字段）。
// 照原样逐点插值，车辆和步兵会走一下、停一下；按固定距离判断瞬移，直升机每秒七八十米的正常位移
// 也会被当成瞬移，变成原地停住再跳过去。这里按两次位置变化之间的时间和速度来判断。
// 本模块不依赖 three.js，也没有其他导入，测试直接加载。

/** 位移小于它（米）算位置没变。 */
const SAME = 0.05;
/** 两次位置变化相隔不超过它（秒）时，中间位置没变的采样当作没有：单位一直在走。 */
const GAP = 3;
/** 停过一段时间之后，从下一次位置变化前这么久（秒）开始移动。约为回放里位置更新的间隔。 */
const LEAD = 1;
/** 短于它（米）的位移从不当作瞬移。 */
const JUMP = 40;

/**
 * raw 为 [t, x, y, z, …]（秒与场景坐标），maxSpeed 为该单位的最大合理速度（米每秒）。
 * 返回整理后的轨迹（相邻采样线性插值即可平滑播放）和瞬移时刻（轨迹在这些时刻截断）。
 */
export function smoothTrack(raw: ArrayLike<number>, maxSpeed: number): { track: Float32Array; breaks: number[] } {
  const n = Math.floor(raw.length / 4);
  const out: number[] = [];
  const breaks: number[] = [];
  if (!n) return { track: new Float32Array(0), breaks };
  const push = (t: number, i: number) => out.push(t, raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]);
  const moved = (i: number, j: number) =>
    Math.hypot(raw[i * 4 + 1] - raw[j * 4 + 1], raw[i * 4 + 2] - raw[j * 4 + 2], raw[i * 4 + 3] - raw[j * 4 + 3]) > SAME;
  push(raw[0], 0);
  // a 为最近一次位置变化的采样；其后位置没变的采样等下一次变化到来时再决定去留
  let a = 0;
  for (let b = 1; b < n; b++) {
    if (!moved(b, b - 1)) continue;
    const ta = raw[a * 4], tb = raw[b * 4];
    if (tb - ta > GAP) {
      // 真的停过：停到最后一个重复采样，或下一次变化前 LEAD 秒，取较晚者
      const stale = b - 1 > a ? raw[(b - 1) * 4] : ta;
      const hold = Math.max(stale, tb - LEAD);
      if (hold > ta) push(hold, a);
    }
    const k = out.length - 4;
    const d = Math.hypot(raw[b * 4 + 1] - out[k + 1], raw[b * 4 + 2] - out[k + 2], raw[b * 4 + 3] - out[k + 3]);
    if (d > JUMP && d / Math.max(tb - out[k], 1e-3) > maxSpeed) {
      // 瞬移（下车、进楼、出生点调整）：停在原处，到时刻再跳过去
      if (tb - 0.01 > out[k]) out.push(tb - 0.01, out[k + 1], out[k + 2], out[k + 3]);
      breaks.push(tb);
    }
    push(tb, b);
    a = b;
  }
  // 末尾一段位置没变：停到最后一个采样
  if (a < n - 1) push(raw[(n - 1) * 4], n - 1);
  return { track: Float32Array.from(out), breaks };
}
