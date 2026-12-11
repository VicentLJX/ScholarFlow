import assert from "node:assert/strict";
import { test } from "node:test";
import { layoutPages, pageAt, visibleRange, readingAnchor, restoreAnchor } from "../src/pdf/scrollLayout.ts";

const letter = { width: 600, height: 800 };
const mixed = new Map([[1, letter], [2, { width: 800, height: 600 }]]);

test("continuous layout tracks mixed dimensions and renders only nearby pages", () => {
  const layout = layoutPages(1000, mixed, 648, null);
  assert.equal(layout.pages[0].width, 600);
  assert.equal(layout.pages[1].height, 450);
  const second = layout.pages[1];
  assert.equal(pageAt(layout, second.top + 30), 2);
  assert.deepEqual(visibleRange(layout, second.top + 20, 250), [1, 3]);
  const far = layout.pages[799];
  assert.deepEqual(visibleRange(layout, far.top + 20, 250), [799, 801]);
});

test("new page sizes and zoom retain the reading position within the same page", () => {
  const before = layoutPages(40, mixed, 648, 1);
  const box = before.pages[9];
  const anchor = readingAnchor(before, box.top + 260, 0, 648, 400);
  assert.equal(anchor.page, 10);
  const after = layoutPages(40, new Map([...mixed, [4, { width: 430, height: 1030 }]]), 648, 2);
  const restored = restoreAnchor(after, anchor, 648, 400);
  const confirmed = readingAnchor(after, restored.top, restored.left, 648, 400);
  assert.deepEqual(confirmed, anchor);
});

test("the page near a gutter follows the nearest page and does not go out of bounds", () => {
  const layout = layoutPages(2, mixed, 648, 1);
  assert.equal(pageAt(layout, 0), 1);
  assert.equal(pageAt(layout, layout.pages[1].top - 2), 2);
  assert.equal(pageAt(layout, Number.MAX_SAFE_INTEGER), 2);
});

test("parallel translation fits two original page widths without stretching either", () => {
  const sizes = new Map([[1, { width: 600, height: 800 }]]);
  const single = layoutPages(1, sizes, 1048, null);
  const parallel = layoutPages(1, sizes, 1048, null, 2);
  assert.equal(parallel.pages[0].width, single.pages[0].width);
  assert.equal(parallel.pages[0].height, single.pages[0].height / 2);
  assert.ok(Math.abs(parallel.pages[0].width / 2 / parallel.pages[0].height - 600 / 800) < 1e-10);
});
