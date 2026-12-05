import { shallowRef, watch } from "vue";
import { useSnapshot } from "./engine";

/**
 * 按页面上的玩家批量读本地统计。新战报入库后刷新，丢弃旧请求的结果。
 * 统计还依赖别的本地数据（如玩家资料）时，用 `revision` 给出它的版本，变化后重读。
 */
export function usePlayerValues<T>(playerIds: () => number[], load: (ids: number[]) => Promise<Partial<Record<number, T>>>, revision?: () => unknown) {
  const snapshot = useSnapshot();
  const values = shallowRef<Partial<Record<number, T>>>({});
  watch([
    () => [...new Set(playerIds())].sort((a, b) => a - b).join(","),
    () => snapshot.value?.archive.seq,
    () => revision?.(),
  ], async ([ids], _, onCleanup) => {
    let stale = false;
    onCleanup(() => { stale = true; });
    if (!ids) { values.value = {}; return; }
    try {
      const next = await load(ids.split(",").map(Number));
      if (!stale) values.value = next;
    } catch {
      if (!stale) values.value = {};
    }
  }, { immediate: true });
  return values;
}
