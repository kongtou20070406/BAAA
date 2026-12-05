import { onBeforeUnmount, ref, watch } from "vue";
import type { Ref } from "vue";
import type { Snapshot } from "./bindings/Snapshot";
import type { MatchReportView } from "./bindings/MatchReportView";
import { commands, errorText } from "./engine";

export function useCurrentReport(snapshot: Ref<Snapshot | null>, selectId = () => {
  const match = snapshot.value?.current;
  return match?.phase === "ended" ? match.matchId : null;
}) {
  const report = ref<MatchReportView | null>(null);
  const failure = ref<string | null>(null);
  let ticket = 0;
  watch([selectId, () => snapshot.value?.archive.seq], async ([id]) => {
    const request = ++ticket;
    if (report.value?.matchId !== id) report.value = null;
    failure.value = null;
    if (id == null) return;
    try {
      const result = await commands.matchReport(id);
      if (request === ticket) report.value = result?.matchId === id ? result : null;
    } catch (error) {
      if (request === ticket) failure.value = errorText(error);
    }
  }, { immediate: true });
  onBeforeUnmount(() => { ++ticket; });
  return { report, failure };
}
