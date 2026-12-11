import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { getDocument } from "pdfjs-dist/legacy/build/pdf.mjs";

test("the original sample can be parsed offline as a two-page PDF", async () => {
  const fixture = new URL("../fixtures/ScholarFlow Sample - North Star.pdf", import.meta.url);
  const standardFontDataUrl = fileURLToPath(new URL("../node_modules/pdfjs-dist/standard_fonts/", import.meta.url));
  const task = getDocument({ data: new Uint8Array(await readFile(fixture)), standardFontDataUrl });
  try {
    const pdf = await task.promise;
    assert.equal(pdf.numPages, 2);
    const page = await pdf.getPage(2);
    const text = await page.getTextContent();
    assert.ok(text.items.some(item => item.str === "Attachment preview - page two"));
  } finally {
    await task.destroy();
  }
});
