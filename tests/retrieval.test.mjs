import { test } from "node:test";
import assert from "node:assert/strict";
import { chunkPages, documentPrompt, rankPassages, tokens, verifyDocumentAnswer } from "../src/pdf/retrieval.ts";

const pages = [
  "Introduction. This synthetic study surveys coastal transects along the northern shore.",
  "Methods. Sediment cores were sampled at twelve stations.   Each core was dated with lead isotopes.",
  "结果。沉积速率在河口附近最高，向外海逐渐降低。讨论部分比较了三种模型。",
];

test("tokens mix Latin words and CJK bigrams", () => {
  assert.deepEqual(tokens("The Sediment cores"), ["sediment", "cores"]);
  assert.deepEqual(tokens("沉积速率"), ["沉积", "积速", "速率"]);
  assert.deepEqual(tokens("河"), ["河"]);
});

test("pages become passages that keep their page numbers", () => {
  const passages = chunkPages(pages);
  assert.deepEqual(passages.map(passage => passage.page), [1, 2, 3]);
  assert.equal(passages[1].text, "Methods. Sediment cores were sampled at twelve stations. Each core was dated with lead isotopes.");
  const long = chunkPages([Array.from({ length: 40 }, (_, index) => `Sentence number ${index} about cores.`).join(" ")]);
  assert.ok(long.length > 1);
  assert.ok(long.every(passage => passage.page === 1 && passage.text.length <= 1400));
  assert.deepEqual(chunkPages(["", "   "]), []);
});

test("ranking returns the relevant passages within budget", () => {
  const passages = chunkPages(pages);
  const ranked = rankPassages(passages, "How were the sediment cores dated?");
  assert.equal(ranked[0].page, 2);
  assert.equal(ranked[0].id, "P1");
  assert.equal(rankPassages(passages, "沉积速率在哪里最高")[0].page, 3);
  assert.deepEqual(rankPassages(passages, "the of and"), []);
  assert.deepEqual(rankPassages(passages, "sediment", 10), []);
});

test("answers need verbatim quotes from the named passage", () => {
  const ranked = rankPassages(chunkPages(pages), "sediment cores dated");
  const prompt = documentPrompt("How were cores dated?", ranked);
  assert.match(prompt, /"id":"P1","page":2/);
  const good = verifyDocumentAnswer(JSON.stringify({ answer: "With lead isotopes.", citations: [{ passage: "P1", quote: "dated with   lead isotopes." }] }), ranked);
  assert.deepEqual(good, { answer: "With lead isotopes.", citations: [{ id: "P1", page: 2, quote: "dated with lead isotopes." }] });
  const fenced = verifyDocumentAnswer("```json\n" + JSON.stringify({ answer: "A.", citations: [{ passage: "P1", quote: "twelve stations" }] }) + "\n```", ranked);
  assert.equal(fenced?.citations[0].page, 2);
  for (const bad of [
    { answer: "Fabricated.", citations: [{ passage: "P1", quote: "dated with carbon isotopes." }] },
    { answer: "Wrong passage.", citations: [{ passage: "P9", quote: "dated with lead isotopes." }] },
    { answer: "No evidence.", citations: [] },
    { answer: "Mixed.", citations: [{ passage: "P1", quote: "twelve stations" }, { passage: "P1", quote: "invented text here" }] },
    { answer: "Extra.", citations: [{ passage: "P1", quote: "twelve stations", page: 99 }] },
    { answer: "", citations: [{ passage: "P1", quote: "twelve stations" }] },
  ]) assert.equal(verifyDocumentAnswer(JSON.stringify(bad), ranked), null);
  assert.equal(verifyDocumentAnswer("not json", ranked), null);
});

test("whole-document extraction keeps the opening passage and verifies every field", async () => {
  const { rankForExtraction, documentExtractionPrompt, verifyDocumentExtraction } = await import("../src/pdf/retrieval.ts");
  const passages = chunkPages(pages);
  const ranked = rankForExtraction(passages, ["方法", "结果"]);
  assert.equal(ranked[0].page, 1);
  assert.equal(ranked[0].id, "P1");
  assert.ok(ranked.some(passage => passage.page === 2), "the Methods page matches the English cue for 方法");
  assert.match(documentExtractionPrompt(["方法"], ranked), /"fields":\["方法"\]/);
  const methods = ranked.find(passage => passage.page === 2);
  const good = verifyDocumentExtraction(JSON.stringify({ fields: {
    方法: { value: "Dated sediment cores", passage: methods.id, quote: "dated with lead isotopes." },
  } }), ranked, ["方法", "结果"]);
  assert.deepEqual(good?.fields, { 方法: "Dated sediment cores" });
  assert.equal(good?.evidence[0].page, 2);
  assert.equal(good?.evidence[0].excerpt, methods.text);
  for (const bad of [
    { fields: { 方法: { value: "X", passage: methods.id, quote: "dated with carbon isotopes." } } },
    { fields: { 未要求: { value: "X", passage: methods.id, quote: "twelve stations" } } },
    { fields: { 方法: { value: "X", passage: "P99", quote: "twelve stations" } } },
    { fields: { 方法: { value: "", passage: methods.id, quote: "twelve stations" } } },
    { fields: { 方法: { value: "X", passage: methods.id, quote: "twelve stations", page: 2 } } },
    { fields: {} },
    { fields: { 方法: { value: "X", passage: methods.id, quote: "twelve stations" } }, quote: "extra" },
  ]) assert.equal(verifyDocumentExtraction(JSON.stringify(bad), ranked, ["方法", "结果"]), null);
});

test("Chinese questions expand into English search terms without including paper content", async () => {
  const { rankForQuestion } = await import("../src/pdf/retrieval.ts");
  const passages = chunkPages([
    "A paper on coastal experiments and equipment. A general description.",
    "Vortex-induced vibration was recorded in the flexible riser. Its lock-in regime began at 0.8 m/s.",
    "The wave camera tracked the vessel's position. Procedures are given in the appendix.",
  ]);
  let requests = 0;
  const ranking = await rankForQuestion(passages, "立管什么时候发生涡激振动锁定？", {
    previousQuestion: "这篇研究讨论了什么？",
    expand: async prompt => {
      requests += 1;
      assert.match(prompt, /涡激振动锁定/);
      assert.match(prompt, /这篇研究讨论了什么/);
      assert.doesNotMatch(prompt, /flexible riser|lock-in regime|wave camera/);
      return '{"terms":["vortex-induced vibration","riser","lock-in velocity"]}';
    },
  });
  assert.equal(requests, 1);
  assert.equal(ranking[0].page, 2);
  assert.match(documentPrompt("立管什么时候锁定？", ranking), /"page":2/);
  const english = await rankForQuestion(passages, "What did the wave camera track?", {
    expand: async () => assert.fail("English-only retrieval should not send an expansion request"),
  });
  assert.equal(english[0].page, 3);
});

test("local terminology survives expansion errors and cancellation stops retrieval", async () => {
  const { rankForQuestion, verifyEnglishTerms } = await import("../src/pdf/retrieval.ts");
  const passages = chunkPages(["The observations showed a typical range.", "Sampling frequency was 50 Hz."]);
  assert.equal((await rankForQuestion(passages, "采样频率是多少？", {
    expand: async () => { throw new Error("模拟模型离线"); },
  }))[0].page, 2);
  assert.deepEqual(verifyEnglishTerms('{"terms":[" RMSE ","rmse","采样频率",null]}'), ["rmse"]);
  assert.deepEqual(verifyEnglishTerms('{"terms":["sampling"],"answer":"not a lookup"}'), []);
  const controller = new AbortController();
  await assert.rejects(rankForQuestion(passages, "采样频率是多少？", {
    expand: async () => { controller.abort(); return '{"terms":["sampling"]}'; },
    signal: controller.signal,
  }), { name: "AbortError" });
});
