import { useEffect, useRef } from "react";
import type { PdfPageView } from "./renderer";
import { normalizeTranslationText } from "./translationText";
import type { PageTranslation } from "./translationText";
import { overlaps, safeTextBackground } from "./translationRaster";
import type { PixelBox } from "./translationRaster";

function paintTranslation(ctx: CanvasRenderingContext2D, view: PdfPageView, page: PageTranslation) {
  const source = view.canvas;
  const bounds = source.getBoundingClientRect();
  if (!bounds.width || !bounds.height) return;
  const sx = source.width / bounds.width;
  const sy = source.height / bounds.height;
  const range = view.textLayer.ownerDocument.createRange();
  const positions = view.textRuns.flatMap((span, id) => {
    const node = span.firstChild;
    if (!node?.textContent?.trim() || !view.textLayer.contains(span)) return [];
    range.selectNodeContents(node);
    const rect = range.getBoundingClientRect();
    if (!rect.width || !rect.height) return [];
    const box = {
      left: Math.floor((rect.left - bounds.left) * sx),
      top: Math.floor((rect.top - bounds.top) * sy),
      right: Math.ceil((rect.right - bounds.left) * sx),
      bottom: Math.ceil((rect.bottom - bounds.top) * sy),
    };
    return [{ id, box, text: normalizeTranslationText(node.textContent) }];
  });
  const byId = new Map(positions.map(position => [position.id, position]));

  for (const region of page.regions) {
    const text = page.entries[region.id];
    if (!text) continue;
    const fragments = region.fragments.flatMap(fragment => {
      const position = byId.get(fragment.id);
      return position?.text === normalizeTranslationText(fragment.source) ? [position] : [];
    });
    if (fragments.length !== region.fragments.length) continue;
    const boxes = fragments.map(({ box }) => box);
    const target = {
      left: Math.min(...boxes.map(box => box.left)), top: Math.min(...boxes.map(box => box.top)),
      right: Math.max(...boxes.map(box => box.right)), bottom: Math.max(...boxes.map(box => box.bottom)),
    };
    if (target.left < 0 || target.top < 0 || target.right > source.width || target.bottom > source.height) continue;
    const ids = new Set(fragments.map(fragment => fragment.id));
    if (positions.some(({ id, box }) => !ids.has(id) && overlaps(target, box))) continue;

    const { left, top, right, bottom } = target;
    const width = right - left;
    const height = bottom - top;
    if (width < 8 || height < 8) continue;
    const color = safeTextBackground(ctx.getImageData(left, top, width, height));
    if (!color) continue;
    // Size to the original strip. If the text cannot fit legibly, keep its source.
    let font = height * 0.79;
    ctx.font = `${font}px "PingFang SC", sans-serif`;
    font *= Math.min(1, (width - 2) / Math.max(1, ctx.measureText(text).width));
    if (font < height * 0.59) continue;
    ctx.fillStyle = `rgb(${color.join(",")})`;
    ctx.fillRect(left, top, width, height);
    ctx.font = `${font}px "PingFang SC", sans-serif`;
    ctx.textBaseline = "middle";
    ctx.fillStyle = "#161616";
    ctx.save();
    ctx.beginPath();
    ctx.rect(left, top, width, height);
    ctx.clip();
    ctx.fillText(text, left, top + height / 2);
    ctx.restore();
  }
}

export function TranslatedCanvas({ view, entries }: { view: PdfPageView; entries?: PageTranslation }) {
  const element = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = element.current;
    if (!canvas) return;
    const source = view.canvas;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return;
    canvas.width = source.width;
    canvas.height = source.height;
    ctx.drawImage(source, 0, 0);
    if (entries?.regions.length) paintTranslation(ctx, view, entries);
    return () => { canvas.width = 0; canvas.height = 0; };
  }, [view, entries]);

  return <canvas ref={element} className="reader-translated-canvas" aria-label="原版式译文" />;
}
