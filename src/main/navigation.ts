// 主窗口里的页面、所选记录和玩家战报预览共用一个回退栈。
import { computed, shallowRef } from "vue";

export type Tab = "match" | "history" | "players" | "reminders" | "settings";
export const tabs: Tab[] = ["match", "history", "players", "reminders", "settings"];
type Source = "local" | "batrace";
type PlayerScope = { id: number; name: string };
type Preview = { id: number; map: string | null };
type Page = {
  tab: Tab; source: Source; player: number | null; preview: Preview | null;
  match: number | null; scope: PlayerScope | null; query: string; historyLimit: number;
};

const params = new URLSearchParams(location.search);
function requestedId(key: string) {
  const id = Number(params.get(key));
  return Number.isFinite(id) && id > 0 ? id : null;
}

export const historyPageSize = 100;
const page = shallowRef<Page>({
  tab: tabs.find(t => t === params.get("tab")) ?? "match", source: "local", player: requestedId("player"),
  preview: null, match: requestedId("match"), scope: null, query: "", historyLimit: historyPageSize,
});
const visits = shallowRef<Page[]>([]);
export const canGoBack = computed(() => visits.value.length > 0);
export const currentTab = computed(() => page.value.tab);
export const selectedPlayer = computed(() => page.value.player);
export const playerSource = computed(() => page.value.source);
export const playerPreview = computed(() => page.value.preview);
export const historyPlayer = computed(() => page.value.scope);
// 自动选中第一场、输入搜索和加载下一页只更新当前页面。
export const selectedMatch = computed({
  get: () => page.value.match,
  set: (match: number | null) => { page.value = { ...page.value, match }; },
});
export const historyQuery = computed({
  get: () => page.value.query,
  set: (query: string) => { page.value = { ...page.value, query, match: null, historyLimit: historyPageSize }; },
});
export const historyLimit = computed({
  get: () => page.value.historyLimit,
  set: (historyLimit: number) => { page.value = { ...page.value, historyLimit }; },
});

function visit(change: Partial<Page>) {
  const current = page.value;
  if ((Object.keys(change) as (keyof Page)[]).every(key => change[key] === current[key])) return;
  visits.value = [...visits.value, current];
  page.value = { ...current, ...change };
}
export function goBack() {
  const previous = visits.value.at(-1);
  if (!previous) return;
  visits.value = visits.value.slice(0, -1);
  page.value = previous;
}
export function openTab(tab: Tab) {
  visit({ tab });
}
export function setPlayerSource(source: Source) {
  visit({ source });
}
export function openPlayerHistory(id: number, name: string) {
  if (currentTab.value === "history" && historyPlayer.value?.id === id && !historyQuery.value) return;
  visit({ tab: "history", scope: { id, name }, query: "", match: null, historyLimit: historyPageSize });
}
export function clearHistoryPlayer() {
  visit({ scope: null, match: null, historyLimit: historyPageSize });
}
export function selectMatch(match: number) {
  visit({ match });
}
export function openMatch(id: number) {
  visit({ tab: "history", scope: null, query: "", match: id, historyLimit: historyPageSize });
}
export function openPlayer(player: number, source: Source = "local") {
  visit({ tab: "players", source, player, preview: null });
}
export function openPlayerSearch() {
  visit({ tab: "players", source: "batrace", player: null, preview: null });
}
export function openPlayerPreview(preview: Preview) {
  visit({ preview });
}
