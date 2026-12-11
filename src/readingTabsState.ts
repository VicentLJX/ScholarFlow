export type ReadingTabsState<T> = { tabs: T[]; activeReader: number | null };

export function removeReadingTabs<T extends { id: number }>(state: ReadingTabsState<T>, ids: readonly number[]): ReadingTabsState<T> {
  const removed = new Set(ids);
  const tabs = state.tabs.filter(tab => !removed.has(tab.id));
  if (tabs.length === state.tabs.length) return state;
  const active = state.activeReader;
  if (active === null || !removed.has(active)) return { tabs, activeReader: active };

  const index = state.tabs.findIndex(tab => tab.id === active);
  const next = state.tabs.slice(index + 1).find(tab => !removed.has(tab.id));
  return { tabs, activeReader: next?.id ?? tabs.at(-1)?.id ?? null };
}
