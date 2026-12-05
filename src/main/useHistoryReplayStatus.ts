import { onScopeDispose, ref, watch, type ObjectDirective } from "vue";
import { archivedReplay, commands } from "../shared/engine";

export function useHistoryReplayStatus() {
  const available = ref(new Set<number>());
  const queued = new Set<number>();
  const checked = new Map<number, { at: number }>();
  const matchIds = new WeakMap<Element, number>();
  let observer: IntersectionObserver | undefined;
  let active = 0;

  // 滚出列表的行无需排队；同一屏最多同时查询两场。
  function checkVisible() {
    for (const id of queued) {
      if (active >= 2) break;
      queued.delete(id);
      const probe = { at: Date.now() };
      if (probe.at - (checked.get(id)?.at ?? 0) < 60_000) continue;
      checked.set(id, probe);
      active++;
      void commands.hasMatchReplay(id).then(found => {
        if (checked.get(id) !== probe) return;
        if (found) available.value.add(id);
        else available.value.delete(id);
      }).catch(() => {
        if (checked.get(id) === probe) checked.delete(id);
      }).finally(() => { active--; checkVisible(); });
    }
  }

  watch(archivedReplay, file => {
    if (!file) return;
    // 下载或导入可能早于本次探测返回。
    checked.set(file.matchId, { at: Date.now() });
    available.value.add(file.matchId);
  }, { flush: "sync" });

  function unobserve(el: Element) {
    const id = matchIds.get(el);
    if (id != null) queued.delete(id);
    matchIds.delete(el);
    observer?.unobserve(el);
  }

  function observe(el: Element, id: number | null) {
    if (id == null) return;
    observer ??= new IntersectionObserver(entries => {
      for (const entry of entries) {
        const match = matchIds.get(entry.target);
        if (match == null) continue;
        if (entry.isIntersecting) queued.add(match);
        else queued.delete(match);
      }
      checkVisible();
    });
    matchIds.set(el, id);
    observer.observe(el);
  }

  const directive: ObjectDirective<HTMLElement, number | null> = {
    mounted: (el, { value }) => observe(el, value),
    updated(el, { value, oldValue }) {
      if (value === oldValue) return;
      unobserve(el);
      observe(el, value);
    },
    unmounted: unobserve,
  };
  onScopeDispose(() => { observer?.disconnect(); queued.clear(); checked.clear(); });
  return { available, directive };
}
