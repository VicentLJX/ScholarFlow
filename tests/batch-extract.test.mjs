import { test } from "node:test";
import assert from "node:assert/strict";
import { extractAll, extractOne, outcomeText } from "../src/pdf/retrieval.ts";

const page = "Methods. Sediment cores were collected at twelve stations and dated with lead isotopes.";

function reply(prompt, quote = "dated with lead isotopes.") {
  const { passages } = JSON.parse(prompt.slice(prompt.indexOf("{")));
  const passage = passages.find(item => item.text.includes("lead"));
  return JSON.stringify({ fields: { 方法: { value: "Dated cores", passage: passage.id, quote } } });
}

test("a verified extraction is saved and a fabricated one is not", async () => {
  const saved = [];
  const good = await extractOne({ pages: async () => ["Intro text about lakes.", page], ask: async prompt => ({ text: reply(prompt), cached: false }), save: async result => { saved.push(result); } }, ["方法"]);
  assert.deepEqual(good, { status: "saved", fields: 1, updated: false });
  const updated = await extractOne({ pages: async () => [page], ask: async prompt => ({ text: reply(prompt), cached: false }), save: async () => "updated" }, ["方法"]);
  assert.deepEqual(updated, { status: "saved", fields: 1, updated: true });
  assert.equal(outcomeText(updated), "已更新 1 个字段");
  assert.equal(saved[0].evidence[0].page, 2);
  const bad = await extractOne({ pages: async () => [page], ask: async prompt => ({ text: reply(prompt, "dated with carbon isotopes."), cached: false }), save: async () => { throw new Error("must not save"); } }, ["方法"]);
  assert.deepEqual(bad, { status: "unverified" });
  assert.deepEqual(await extractOne({ pages: async () => ["   "], ask: async () => "", save: async () => {} }, ["方法"]), { status: "empty" });
  const failed = await extractOne({ pages: async () => [page], ask: async () => { throw "本月 Token 预算不足。"; }, save: async () => {} }, ["方法"]);
  assert.deepEqual(failed, { status: "failed", message: "本月 Token 预算不足。" });
  assert.equal(outcomeText(failed), "本月 Token 预算不足。");
});

test("documents run one at a time and stop when asked", async () => {
  const log = [];
  let running = 0;
  let stop = false;
  await extractAll(["a", "b", "c"], ["方法"], name => ({
    pages: async () => [page],
    ask: async prompt => {
      running += 1; assert.equal(running, 1); await new Promise(resolve => setTimeout(resolve, 5)); running -= 1;
      return { text: reply(prompt), cached: false };
    },
    save: async () => { if (name === "b") stop = true; },
  }), (name, outcome) => log.push(`${name}:${typeof outcome === "string" ? outcome : outcome.status}`), () => stop);
  assert.deepEqual(log, ["a:running", "a:saved", "b:running", "b:saved"]);
});

test("a cached reply that fails verification is retried once without the cache", async () => {
  const calls = [];
  const ask = good => async (prompt, fresh) => {
    calls.push(fresh);
    return { text: reply(prompt, fresh && good ? "dated with lead isotopes." : "fabricated words here"), cached: !fresh };
  };
  const retried = await extractOne({ pages: async () => [page], ask: ask(true), save: async () => "created" }, ["方法"]);
  assert.deepEqual(retried, { status: "saved", fields: 1, updated: false });
  assert.deepEqual(calls, [false, true]);
  calls.length = 0;
  assert.deepEqual(await extractOne({ pages: async () => [page], ask: ask(false), save: async () => {} }, ["方法"]), { status: "unverified" });
  assert.deepEqual(calls, [false, true]);
  calls.length = 0;
  const live = async (prompt, fresh) => { calls.push(fresh); return { text: reply(prompt, "not in the text at all"), cached: false }; };
  assert.deepEqual(await extractOne({ pages: async () => [page], ask: live, save: async () => {} }, ["方法"]), { status: "unverified" });
  assert.deepEqual(calls, [false], "an uncached rejection is not retried");
});
