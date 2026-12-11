import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { getDocument } from "pdfjs-dist/legacy/build/pdf.mjs";
import { normalizedQuad, projectQuad } from "../src/pdf/geometry.ts";
import { readPdfBytes } from "../src/pdf/renderer.ts";
import { buildTextMatches, matchExcerpt } from "../src/pdf/searchText.ts";
import { attachmentForReading } from "../src/library.ts";

const file = new URL("../fixtures/ScholarFlow Sample - North Star.pdf", import.meta.url);
const task = getDocument({ data: new Uint8Array(await readFile(file)) });
const pdf = await task.promise;
const first = await pdf.getPage(1);
const PageViewport = first.getViewport({ scale: 1 }).constructor;
await task.destroy();

test("opening a paper prefers a downloaded PDF and an import shortcut opens the exact attachment", () => {
  const pending = { id: 1, filename: "pending.pdf", available: false, sha256: "", byteSize: 123 };
  const main = { ...pending, id: 2, filename: "main.pdf", available: true };
  const supplement = { ...main, id: 3, filename: "supplement.pdf" };
  const attachments = [pending, main, supplement];
  assert.equal(attachmentForReading(attachments), main);
  assert.equal(attachmentForReading(attachments, 3), supplement);
  assert.throws(() => attachmentForReading(attachments, 1), /尚未下载/);
  assert.throws(() => attachmentForReading(attachments, 4), /已移除/);
  assert.throws(() => attachmentForReading([]), /没有 PDF/);
});

test("a highlight remains anchored across PDF viewport rotation, crop offset, and zoom", () => {
  const viewBox = [25, 15, 625, 815];
  const initial = new PageViewport({ viewBox, userUnit: 2, scale: 0.5, rotation: 90 });
  const rect = { left: 200, top: 150, right: 350, bottom: 180 };
  const quad = normalizedQuad(rect, initial);
  assert.deepEqual(quad, [0.25, 0.25, 0.25, 0.4375, 0.3, 0.4375, 0.3, 0.25]);
  const zoomed = new PageViewport({ viewBox, userUnit: 2, scale: 1.5, rotation: 0 });
  assert.deepEqual(projectQuad(quad, zoomed), [[450, 1800], [450, 1350], [540, 1350], [540, 1800]]);
});

test("highlight rectangles clip to the page and discard empty geometry", () => {
  const viewport = new PageViewport({ viewBox: [0, 0, 200, 400], userUnit: 1, scale: 1, rotation: 0 });
  assert.deepEqual(normalizedQuad({ left: -12, top: 0, right: 80, bottom: 40 }, viewport),
    [0, 1, 0.4, 1, 0.4, 0.9, 0, 0.9]);
  assert.equal(normalizedQuad({ left: -12, top: 0, right: -1, bottom: 40 }, viewport), null);
});

test("a large PDF range is read through bounded, consecutive IPC calls", async () => {
  const calls = [];
  const signal = new AbortController().signal;
  const source = {
    byteLength: 2_000_000,
    async read(offset, length) {
      calls.push([offset, length]);
      return new Uint8Array(length).fill(calls.length).buffer;
    },
  };
  const bytes = await readPdfBytes(source, 100, 900_100, signal);
  assert.deepEqual(calls, [[100, 524288], [524388, 375712]]);
  assert.equal(bytes.length, 900_000);
  assert.deepEqual(Array.from(bytes.slice(524286, 524290)), [1, 1, 2, 2]);
});

test("a truncated PDF byte range rejects instead of reaching the render worker", async () => {
  const source = { byteLength: 20, read: async () => new ArrayBuffer(9) };
  await assert.rejects(readPdfBytes(source, 0, 10, new AbortController().signal), /PDF/);
});

test("cancelling a range read avoids subsequent IPC calls", async () => {
  const controller = new AbortController();
  let calls = 0;
  const source = {
    byteLength: 600_000,
    async read(_offset, length) {
      calls++;
      controller.abort();
      return new ArrayBuffer(length);
    },
  };
  await assert.rejects(readPdfBytes(source, 0, source.byteLength, controller.signal), { name: "AbortError" });
  assert.equal(calls, 1);
});

test("PDF search matches a literal phrase across line breaks and escapes punctuation", () => {
  const search = buildTextMatches("Map (A+B)  Details");
  assert.equal([...search("map AAB details")].length, 0);
  const text = "Summary: MAP (A+B)\ndetails follow.";
  assert.equal(matchExcerpt(text, [...search(text)][0]), "Summary: MAP (A+B) details follow.");
});

test("PDF search returns distinct source offsets for repeated and cross-line matches", () => {
  const page = "🚢 Map (A+B) Details\nmap (a+b)\r\n\tdetails.";
  const hits = [...buildTextMatches(" Map (A+B)   Details ")(page)];
  assert.deepEqual(hits.map(({ start, end }) => [start, page.slice(start, end)]), [
    [3, "Map (A+B) Details"],
    [21, "map (a+b)\r\n\tdetails"],
  ]);
  assert.equal([...buildTextMatches("  ")(page)].length, 0);
  assert.equal([...buildTextMatches("Map (A+B) Details")("Map AAB Details")].length, 0);
});

test("translation keeps separate table cells, formula runs and an out-of-order reference section", async () => {
  const { referenceBoundary, translationRegions, translationPrompt, verifyTranslations } = await import("../src/pdf/translationText.ts");
  const run = (text, x, baseline, width, height = 12, horizontal = true) => ({ text, x, baseline, width, height, horizontal });
  const runs = [
    run("A mixed ", 10, 15, 45), run("font", 55, 15, 20, 11), run(" phrase", 75, 15, 35),
    run("The parameter ", 10, 40, 75), run("α = x^2", 87, 40, 31), run(" is fixed.", 122, 40, 35),
    run("Sampling frequency", 10, 65, 84), run("Prediction error", 145, 65, 90),
    run("50 Hz", 10, 85, 30), run("0.12", 145, 85, 28),
    run("A reference line drawn before the heading", 10, 135, 205),
    run("VI. ", 10, 112, 15), run("Ref", 25, 112, 16), run("erences", 41, 112, 42),
    run("[5] Earlier Reference, volume 23, 2023.", 10, 160, 210),
  ];
  const boundary = referenceBoundary(runs);
  assert.equal(boundary.firstRun, 11);
  assert.deepEqual(translationRegions(runs, boundary).map(({ text, fragments }) => [text, fragments.map(f => f.id)]), [
    ["A mixed font phrase", [0, 1, 2]],
    ["Sampling frequency", [6]], ["Prediction error", [7]],
  ]);
  assert.deepEqual(translationRegions([
    run("The model uses ", 10, 90, 70), run("α", 82, 90, 8), run(" for damping.", 94, 90, 60),
    run("DCRNN", 10, 114, 38), run("0.92", 95, 114, 25),
    run("Publisher", 10, 140, 50), run("https://doi.org/10.1/test", 70, 140, 110), run("March 9, 2026", 190, 140, 70),
  ], null).map(region => region.text), ["The model uses", "for damping."]);
  assert.doesNotMatch(translationPrompt(translationRegions(runs, boundary)), /reference line|Earlier Reference|x\^2|50 Hz/);
  const inputs = [{ id: 0, text: "Accuracy [3] was 0.98." }, { id: 1, text: "A test result." }];
  assert.deepEqual(verifyTranslations('{"0":"准确率 [3] 为 0.98。","1":"测试结果。"}', inputs),
    { 0: "准确率 [3] 为 0.98。", 1: "测试结果。" });
  assert.deepEqual(verifyTranslations('{"0":"准确率 [3] 为 0.99。","1":"测试结果。"}', inputs), { 1: "测试结果。" });
  assert.equal(verifyTranslations('{"0":"方法","5":"其他编号"}', inputs), null);
  assert.equal(verifyTranslations('{"0":"方法","1":"第1行\\n第2行"}', inputs), null);
  assert.deepEqual(referenceBoundary([run("参 考 文 献".replaceAll(" ", ""), 10, 10, 60, 12, false)]),
    { baseline: -Infinity, firstRun: 0 });
  assert.ok(referenceBoundary([
    run("1. Wei P. Earlier results. 2020.", 10, 20, 250),
    run("2. Lee J. Prior experiments. 2023.", 10, 45, 250),
  ]));
});

test("translation preserves shaded cell color and refuses rectangles crossed by rules", async () => {
  const { overlaps, safeTextBackground } = await import("../src/pdf/translationRaster.ts");
  const width = 32;
  const height = 15;
  const data = new Uint8ClampedArray(width * height * 4);
  function set(x, y, rgb) {
    data.set([...rgb, 255], (y * width + x) * 4);
  }
  for (let y = 0; y < height; y++) for (let x = 0; x < width; x++) set(x, y, [232, 241, 248]);
  for (let y = 3; y <= 10; y++) set(10, y, [32, 33, 34]);
  assert.deepEqual(safeTextBackground({ data, width, height }), [232, 241, 248]);
  for (let x = 2; x < width - 2; x++) set(x, 10, [32, 33, 34]);
  assert.equal(safeTextBackground({ data, width, height }), null);
  assert.equal(overlaps({ left: 0, top: 0, right: 10, bottom: 10 }, { left: 10, top: 0, right: 20, bottom: 10 }), false);
});
