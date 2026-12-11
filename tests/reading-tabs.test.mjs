import assert from "node:assert/strict";
import { test } from "node:test";
import { removeReadingTabs } from "../src/readingTabsState.ts";

const tabs = [1, 2, 3, 4].map(id => ({ id }));

test("deleting a paper closes every associated attachment in one update", () => {
  const state = { tabs, activeReader: 2 };
  const remaining = removeReadingTabs(state, [2, 3]);
  assert.deepEqual(remaining, { tabs: [tabs[0], tabs[3]], activeReader: 4 });
  assert.deepEqual(removeReadingTabs(remaining, [4]), { tabs: [tabs[0]], activeReader: 1 });
});

test("closing tabs preserves the library view and an unrelated active attachment", () => {
  const state = { tabs, activeReader: null };
  assert.equal(removeReadingTabs(state, [5]), state);
  assert.equal(removeReadingTabs(state, [1, 2]).activeReader, null);
  assert.equal(removeReadingTabs({ tabs, activeReader: 4 }, [1, 2]).activeReader, 4);
});
