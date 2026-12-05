import type { MatchView } from "./bindings/MatchView";
import type { LogStatus } from "./bindings/LogStatus";
import type { MatchReportView } from "./bindings/MatchReportView";
import type { RosterRow } from "./roster";

export const matchModeNames = { unknown: "对局", ranked: "排位", custom: "自定义", pve: "PvE" };

export function logStatus(log?: LogStatus) {
  if (!log) return { text: "正在连接 BAAA…", needsDirectory: false };
  if (log.error) return { text: `日志读取失败：${log.error}`, needsDirectory: true };
  if (log.selectedFile) return { text: log.ready ? "正在监听选定的日志文件" : "正在读取选定的日志文件…", needsDirectory: false };
  if (log.searching) return { text: "正在自动定位游戏日志…", needsDirectory: false };
  if (!log.dir) return { text: "未找到 GameLogs 目录，BAAA 会继续自动查找。", needsDirectory: true };
  if (!log.ready) return { text: "已定位目录，正在读取日志…", needsDirectory: false };
  if (!log.file) return { text: "目录中还没有游戏日志，等待游戏写入。", needsDirectory: true };
  return { text: "日志已就绪", needsDirectory: false };
}

export function waitingSummary(match: MatchView) {
  if (match.rosterKnown || match.connection !== "connected" || match.phase === "ended") return "";
  const count = match.players.length + Object.keys(match.pendingNames).length;
  return count ? `已连接 ${count} 人` : "等待玩家连接";
}

export function matchSpecs(player: RosterRow, match: MatchView | null, report: MatchReportView | null) {
  if (player.team !== "spectators" && report && showOverlaySpecs(match, report)) {
    return report.specs[player.id] ?? [];
  }
  return [];
}

export function showOverlaySpecs(match: MatchView | null, report: MatchReportView | null = null) {
  return match?.phase === "ended" && match.mode !== "custom" && match.mode !== "pve"
    && report?.matchId === match.matchId && report.mode === "ranked";
}

export function rosterSummary(match: MatchView | null, report: MatchReportView | null = null) {
  if (!match?.rosterKnown) return "";
  const count = (team: string) => match.players.filter(p => p.team === team).length;
  const spectators = count("spectators");
  const mode = report && report.matchId === match.matchId ? report.mode : match.mode;
  return `${matchModeNames[mode]} · ${count("alpha")} v ${count("bravo")}${mode === "pve" ? " 真人" : ""}${spectators ? ` · 旁观 ${spectators} 人` : ""}`;
}
