import { computed, onScopeDispose, ref, shallowRef, watch } from "vue";
import { commands, errorText } from "../shared/engine";
import type { MatchDestructions } from "../shared/bindings/MatchDestructions";
import type { MatchReplay } from "../shared/bindings/MatchReplay";
import type { ReplayPlayer } from "../shared/bindings/ReplayPlayer";

export function replayPlayerName(player: ReplayPlayer): string {
  return player.name || (player.id == null ? "归属未知" : `玩家 #${player.id}`);
}

export function useMatchReplay(selected: () => number | null) {
  const replay = shallowRef<MatchReplay | null>(null);
  const busy = ref("");
  const error = ref("");
  let revision = 0;
  let inFlightRead: { id: number; action: "local" | "import" | "download"; promise: Promise<void> } | null = null;
  const remote = shallowRef<MatchDestructions | null>(null);
  const listLoading = ref(false);
  const listError = ref("");
  const destructions = computed(() => remote.value ?? replay.value);
  let listRevision = 0;

  async function loadDestructions() {
    const id = selected();
    if (id == null || listLoading.value) return;
    const request = ++listRevision;
    listLoading.value = true;
    listError.value = "";
    try {
      const result = await commands.matchDestructions(id);
      if (request === listRevision && (result == null || result.matchId === id)) remote.value = result;
    } catch (err) {
      if (request === listRevision) listError.value = errorText(err);
    } finally {
      if (request === listRevision) {
        listLoading.value = false;
        // Offline scoreboards can use the local destruction list without opening the 3D viewer.
        if (!remote.value && !replay.value) void read("local");
      }
    }
  }

  function read(action: "local" | "import" | "download"): Promise<void> {
    const id = selected();
    if (id == null) return Promise.resolve();
    if (busy.value) {
      // 若同一场比赛已有进行中的读取（如 loadDestructions 触发的后台 local 查档），共享该 Promise，不静默吞掉调用方 await
      if (inFlightRead && inFlightRead.id === id) return inFlightRead.promise;
      return Promise.resolve();
    }
    const request = ++revision;
    const previousError = error.value;
    busy.value = { local: "正在查找本机回放…", import: "正在选择并读取回放…", download: "正在下载回放…" }[action];
    error.value = "";
    const promise = (async () => {
      try {
        const command = { local: commands.matchReplay, import: commands.importReplay, download: commands.downloadReplay }[action];
        const result = await command(id);
        if (request !== revision) return;
        if (result?.matchId === id) replay.value = result;
        else if (action === "import" && !result) error.value = previousError;
      } catch (e) {
        if (request === revision) error.value = errorText(e);
      } finally {
        if (request === revision) {
          busy.value = "";
          inFlightRead = null;
        }
      }
    })();
    inFlightRead = { id, action, promise };
    return promise;
  }

  watch(selected, () => {
    revision++;
    inFlightRead = null;
    listRevision++;
    remote.value = null;
    listLoading.value = false;
    listError.value = "";
    busy.value = "";
    error.value = "";
    replay.value = null;
  }, { immediate: true, flush: "sync" });
  onScopeDispose(() => { revision++; listRevision++; });

  async function reveal() {
    const id = selected();
    if (id == null || busy.value) return;
    const request = ++revision;
    busy.value = "正在定位本机回放…";
    error.value = "";
    try {
      const local = replay.value ?? await commands.matchReplay(id);
      if (request !== revision) return;
      if (local?.matchId !== id) { error.value = "本机未找到本场回放。"; return; }
      replay.value = local;
      await commands.revealFileLocation(local.path);
    } catch (e) {
      if (request === revision) error.value = errorText(e);
    } finally {
      if (request === revision) busy.value = "";
    }
  }

  const byPlayer = computed(() => new Map(destructions.value?.players.map(p => [p.id, p])));
  const targets = computed(() => {
    const units = new Map<number, { name: string; owner: string }>();
    for (const p of destructions.value?.players ?? []) {
      for (const unit of p.units) {
        if (unit.netId != null) units.set(unit.netId, { name: unit.name, owner: replayPlayerName(p) });
      }
    }
    return units;
  });
  return { replay, destructions, listError, listLoading, loadDestructions, busy, error, read, reveal, byPlayer, targets };
}
