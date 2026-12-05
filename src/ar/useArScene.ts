import { invoke, isTauri } from "@tauri-apps/api/core";
import { computed, onScopeDispose, shallowRef, watch } from "vue";
import { useBattle } from "../shared/battle";
import { buildDynamicHotspots, objectiveOwnership, type DynamicHotspot } from "../shared/dynamic-hotspots";
import { useSnapshot } from "../shared/engine";
import { fetchMapIndex, inferLiveMapLayout, loadMapBrief, matchMapIndexEntry, type MapBrief } from "../shared/map-brief";
import { useSetting } from "../shared/settings";

type Pin = Pick<DynamicHotspot, "id" | "kind" | "x" | "z" | "label" | "tag" | "priority">;
interface Scene { slug: string | null; phase: number; pins: Pin[] }

/** The AR window owns its subscription even when the two brief cards are closed. */
export function useArScene() {
  if (!isTauri()) return;
  const snapshot = useSnapshot();
  const battle = useBattle();
  const consent = useSetting(snapshot, "ui.compliance");
  const active = computed(() => {
    const state = snapshot.value;
    if (!state?.log.ready || state.log.error || !consent.value.arGroundOverlay) return null;
    const replay = state.replay;
    if (replay) return replay.map ? {
      id: `replay-${replay.matchId}-${state.log.file}`, map: replay.map,
      side: replay.players.find(p => p.id === state.selfId)?.team,
    } : null;
    const match = state.current;
    if (match?.map && (match.phase === "deployment" || match.phase === "inBattle")) {
      return { id: `match-${match.matchId}-${state.log.file}`, map: match.map, side: match.selfTeam };
    }
    return null;
  });
  const loaded = shallowRef<{slug: string; brief: MapBrief} | null>(null);
  const base = `${import.meta.env.BASE_URL}replay-maps`;
  const layout = computed(() => inferLiveMapLayout(snapshot.value));
  watch([() => active.value?.id, () => active.value?.map, layout], async ([, name, selectedLayout], _, onCleanup) => {
    let current = true;
    onCleanup(() => { current = false; });
    loaded.value = null;
    if (!name) return;
    try {
      const entry = matchMapIndexEntry(await fetchMapIndex(base), name);
      if (!entry || !current) return;
      const brief = await loadMapBrief(entry.slug, base, selectedLayout);
      if (current) loaded.value = {slug: entry.slug, brief};
    } catch (error) {
      if (current) console.warn("地面标记无法读取地图", error);
    }
  }, { immediate: true, flush: "sync" });

  // A pending IPC must finish before its replacement, especially when changing maps.
  let pending: Scene | null = null;
  let sending = false;
  let disposed = false;
  async function publish(scene: Scene) {
    pending = scene;
    if (sending) return;
    sending = true;
    try {
      while (pending && !disposed) {
        const next = pending;
        pending = null;
        await invoke("set_ar_scene", { ...next });
      }
    } catch (error) {
      console.warn("地面标记场景同步失败", error);
    } finally {
      sending = false;
      if (pending && !disposed) void publish(pending);
    }
  }
  watch([loaded, battle, () => active.value?.side], ([map, hud, side]) => {
    const phase = hud?.phase ?? 1;
    if (!map || !active.value) {
      void publish({slug: null, phase, pins: []});
      return;
    }
    const perspectiveSide = side === "bravo" ? "bravo" : "alpha";
    const teamKnown = side === "alpha" || side === "bravo";
    const pins = buildDynamicHotspots({
      brief: map.brief, phase, phaseRemainingSecs: hud?.phaseRemainingSecs ?? null,
      perspectiveSide, enemySide: perspectiveSide === "alpha" ? "bravo" : "alpha",
      objectiveStates: teamKnown ? objectiveOwnership(map.brief, hud) : {},
      ownConquest: teamKnown ? hud?.own.conquest : undefined,
      enemyConquest: teamKnown ? hud?.enemy.conquest : undefined,
      ownZones: teamKnown ? hud?.own.zones : undefined,
      enemyZones: teamKnown ? hud?.enemy.zones : undefined,
    }).map(({id, kind, x, z, label, tag, priority}) => ({id, kind, x, z, label, tag, priority}));
    void publish({slug: map.slug, phase, pins});
  }, { immediate: true });
  onScopeDispose(() => { disposed = true; pending = null; });
}
