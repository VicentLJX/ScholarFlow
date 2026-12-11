import { test } from "node:test";
import assert from "node:assert/strict";
import { profileFor } from "../src/aiTasks.ts";

test("a task uses its assigned model, falling back to the default", () => {
  const general = { id: "general" }, translator = { id: "translator" };
  const hub = { profiles: [general, translator], defaultId: "general", taskModels: { translate: "translator" } };
  assert.equal(profileFor(hub, "translate"), translator);
  assert.equal(profileFor(hub, "question"), general);
  assert.equal(profileFor(hub), general);
  assert.equal(profileFor({ ...hub, taskModels: { translate: "removed" } }, "translate"), general);
  assert.equal(profileFor({ profiles: [], defaultId: null }, "extract"), undefined);
});
