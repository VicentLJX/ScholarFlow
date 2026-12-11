import type { PDFPageProxy } from "pdfjs-dist";
import type { PdfTextRun } from "./renderer";

type TextContent = Awaited<ReturnType<PDFPageProxy["getTextContent"]>>;
type PageProjection = Pick<ReturnType<PDFPageProxy["getViewport"]>, "rotation" | "convertToViewportPoint">;

export function layoutTextRuns({ items, styles }: TextContent, viewport: PageProjection, userUnit: number): PdfTextRun[] {
  return items.flatMap(item => {
    if (!("str" in item)) return [];
    const [x, baseline] = viewport.convertToViewportPoint(item.transform[4], item.transform[5]);
    return [{
      text: item.str, x, baseline, width: item.width * userUnit, height: item.height * userUnit,
      horizontal: viewport.rotation === 0 && item.dir === "ltr" && item.transform[0] > 0
        && Math.abs(item.transform[1]) < 0.001 && !styles[item.fontName]?.vertical,
    }];
  });
}
