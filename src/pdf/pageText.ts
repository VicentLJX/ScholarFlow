import { invoke } from "@tauri-apps/api/core";
import type { PdfDocument } from "./renderer";
import { MAX_DOCUMENT_PAGES } from "./retrieval";

/** Text of every page of an open document, for whole-document AI tasks. */
export async function documentText(pdf: PdfDocument, signal: AbortSignal): Promise<string[]> {
  if (pdf.pageCount > MAX_DOCUMENT_PAGES) throw new Error(`整篇分析 最多支持 ${MAX_DOCUMENT_PAGES} 页的 PDF。`);
  const texts: string[] = [];
  for (let page = 1; page <= pdf.pageCount; page += 1) texts.push(await pdf.text(page, signal));
  return texts;
}

/** Opens a stored PDF attachment without showing it, reads all page text and closes it again. */
export async function attachmentText(attachment: { id: number; byteSize: number }, signal: AbortSignal): Promise<string[]> {
  const { pdfjsRenderer } = await import("./pdfjs");
  const pdf = await pdfjsRenderer.load({
    byteLength: attachment.byteSize,
    read: (offset, length) => invoke<ArrayBuffer>("read_pdf_range", { id: attachment.id, offset, length }),
  }, signal);
  try { return await documentText(pdf, signal); }
  catch (cause) {
    throw cause instanceof Error && cause.name === "PasswordException" ? new Error("文档受密码保护，已跳过。") : cause;
  }
  finally { await pdf.close().catch(() => undefined); }
}
