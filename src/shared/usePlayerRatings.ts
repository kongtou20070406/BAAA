import { computed } from "vue";
import type { StrengthRating } from "./bindings/StrengthRating";
import { commands, useSnapshot } from "./engine";
import { ratingMode, type DisplayPage } from "./player-display";
import { useMaggotRatings } from "./useMaggotRatings";
import { usePlayerValues } from "./usePlayerValues";

export type PlayerRating = string | StrengthRating;

export function usePlayerRatings(page: DisplayPage, playerIds: () => number[], careerRevision?: () => unknown) {
  const snapshot = useSnapshot();
  const mode = computed(() => ratingMode(snapshot.value, page));
  const maggot = useMaggotRatings(() => mode.value === "maggot" ? playerIds() : []);
  const strength = usePlayerValues(() => mode.value === "strength" ? playerIds() : [], commands.strengthRatings,
    () => mode.value === "strength" ? careerRevision?.() : undefined);

  return computed<Partial<Record<number, PlayerRating>>>(() => {
    if (mode.value === "strength") return strength.value;
    if (mode.value === "maggot") return maggot.value;
    return {};
  });
}
