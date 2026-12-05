import { commands } from "./engine";
import { usePlayerValues } from "./usePlayerValues";

function rating(score: number): string {
  const rounded = Math.round(score);
  if (rounded <= 2) return "神";
  if (rounded <= 4) return "大腿";
  if (rounded <= 6) return "平均";
  if (rounded <= 8) return "小蛆";
  return "大蛆";
}

export function useMaggotRatings(playerIds: () => number[]) {
  return usePlayerValues(playerIds, async ids => {
    const scores = await commands.maggotScores(ids);
    return Object.fromEntries(Object.entries(scores).flatMap(([id, score]) =>
      score == null ? [] : [[id, `${score.toFixed(1)} ${rating(score)}`] as const]));
  });
}
