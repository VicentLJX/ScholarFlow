import { test } from "node:test";
import assert from "node:assert/strict";
import { evidencePrompt, verifyEvidence, verifyExtraction } from "../src/pdf/evidence.ts";

test("evidence must be a contiguous part of the selected PDF text", () => {
  const source = "The North Star\n   tracks a coastal transect.";
  assert.deepEqual(verifyEvidence('{"answer":"A coastal transect.","quote":"tracks a coastal transect."}', source), {
    answer: "A coastal transect.", quote: "tracks a coastal transect.",
  });
  assert.equal(verifyEvidence('{"answer":"Fabricated.","quote":"The Moon tracks a coastal transect."}', source), null);
  assert.equal(verifyEvidence('{"answer":"Fabricated.","quote":"The North Star coastal transect."}', source), null);
  assert.equal(verifyEvidence('{"answer":"Fabricated.","quote":"The North Star","page":99}', source), null);
  assert.equal(verifyEvidence('```json\n{"answer":"A transect.","quote":"Star tracks"}\n```', source)?.quote, "Star tracks");
});

test("matrix extraction accepts only requested fields with a verified quote", () => {
  const excerpt = "System tested on a coastal transect.";
  const raw = '{"fields":{"研究地点":"海岸航线"},"quote":"a coastal transect."}';
  assert.deepEqual(verifyExtraction(raw, excerpt, ["研究地点"]), { fields: { 研究地点: "海岸航线" }, quote: "a coastal transect." });
  assert.equal(verifyExtraction(raw, excerpt, ["方法"]), null);
  assert.equal(verifyExtraction(raw, "different source", ["研究地点"]), null);
  assert.ok(evidencePrompt("extract", excerpt, "", ["研究地点"]).includes('"fields":["研究地点"]'));
});

test("each PDF task includes only the explicit selected excerpt", () => {
  const text = "Line one\nLine two";
  const ask = evidencePrompt("question", text, "What is described?");
  const translate = evidencePrompt("translate", text, "英语");
  assert.match(ask, /逐字引用/);
  assert.match(translate, /双语/);
  assert.match(translate, /英语/);
  assert.ok(ask.includes(JSON.stringify(text)));
  assert.ok(translate.includes(JSON.stringify(text)));
});
