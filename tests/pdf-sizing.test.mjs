import { test } from "node:test";
import assert from "node:assert/strict";
import { canvasScale } from "../src/pdf/geometry.ts";

test("PDF preview fits its available width and caps resolution on dense displays", () => {
  assert.deepEqual(canvasScale(600, 450, 3), { screen: 0.75, bitmap: 1.5 });
  assert.deepEqual(canvasScale(600, 900, 1), { screen: 1.5, bitmap: 1.5 });
  const large = canvasScale(1600, 2700, 2, 12000);
  assert.ok(large.bitmap * 12000 <= 4096);
  assert.equal(large.screen, 2700 / 1600);
});
