import { AppendOnlyStreamTarget, CanvasSource, getFirstEncodableVideoCodec, Mp4OutputFormat, Output, QUALITY_HIGH } from "mediabunny";

import type { ClipRange } from "./video-export";
import { VIDEO_FPS as FPS } from "./video-preview";

/** 由输出帧序号决定比赛时间，慢机器也能按指定倍速生成完整片段。 */
export async function encodeClip(
  clip: ClipRange, signal: AbortSignal,
  draw: (ctx: CanvasRenderingContext2D, matchTime: number) => void,
  progress: (fraction: number) => void,
) {
  const canvas = document.createElement("canvas");
  canvas.width = clip.size.width;
  canvas.height = clip.size.height;
  const ctx = canvas.getContext("2d", { alpha: false });
  if (!ctx) throw new Error("无法创建视频画布。");
  const codec = await getFirstEncodableVideoCodec(["avc", "vp9"], { width: canvas.width, height: canvas.height, quality: QUALITY_HIGH });
  signal.throwIfAborted();
  if (!codec) throw new Error(`当前设备无法编码 ${canvas.width} × ${canvas.height} 的视频。请尝试较低分辨率或更新浏览器 / WebView2。`);

  // 按片段交给 Blob 存储，避免长回放在 JS 堆中申请一个与整部影片等大的连续数组。
  const parts: Blob[] = [];
  const target = new AppendOnlyStreamTarget(new WritableStream<Uint8Array>({
    write(bytes) { parts.push(new Blob([bytes.slice()])); },
  }));
  const output = new Output({ format: new Mp4OutputFormat({ fastStart: "fragmented" }), target });
  const source = new CanvasSource(canvas, { codec, quality: QUALITY_HIGH, keyFrameInterval: 2 });
  output.addVideoTrack(source, { frameRate: FPS });
  const duration = (clip.end - clip.start) / clip.speed;
  const frames = Math.max(1, Math.ceil(duration * FPS - 1e-8));
  try {
    await output.start();
    let lastYield = performance.now();
    for (let i = 0; i < frames; i++) {
      signal.throwIfAborted();
      const timestamp = i / FPS;
      draw(ctx, clip.start + timestamp * clip.speed);
      await source.add(timestamp, Math.min(1 / FPS, duration - timestamp));
      if (performance.now() - lastYield >= 80) {
        progress((i + 1) / frames);
        await new Promise(resolve => setTimeout(resolve, 0));
        lastYield = performance.now();
      }
    }
    signal.throwIfAborted();
    await output.finalize();
    signal.throwIfAborted();
    return new Blob(parts, { type: "video/mp4" });
  } finally {
    if (output.state === "started") await output.cancel();
  }
}
