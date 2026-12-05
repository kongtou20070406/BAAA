// 预览页的“实际对局”数据：本机 .local/replay-scenes 里由 `bax replay-scene` 导出的场景文件。
// 含真实玩家名与编号，只在本机开发服务器上读取。逐帧绘制在 src/replay/playback.ts。

import { prepareScene, type ReplayScene, type SceneFile } from "../replay";

export interface MatchEntry { match: number; map: string | null; mapName: string; duration: number; file: string }

const BASE = "/.local/replay-scenes/";

export async function loadMatchIndex(): Promise<MatchEntry[]> {
  const r = await fetch(BASE + "index.json");
  if (!r.ok) throw new Error(`index.json ${r.status}`);
  return r.json();
}

export async function loadMatch(entry: MatchEntry): Promise<ReplayScene> {
  const r = await fetch(BASE + entry.file);
  if (!r.ok) throw new Error(`${entry.file} ${r.status}`);
  return prepareScene(await r.json() as SceneFile);
}
