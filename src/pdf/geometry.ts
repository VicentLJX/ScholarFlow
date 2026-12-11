export function canvasScale(sourceWidth: number, availableWidth: number, density: number, sourceHeight = sourceWidth) {
  const screen = availableWidth / sourceWidth;
  const bitmap = Math.min(screen * Math.min(density, 2), 4096 / Math.max(sourceWidth, sourceHeight));
  return { screen, bitmap };
}

export type PdfQuad = [number, number, number, number, number, number, number, number];

type Rectangle = { left: number; top: number; right: number; bottom: number };

type ViewportProjection = {
  width: number;
  height: number;
  viewBox: number[];
  convertToPdfPoint(x: number, y: number): number[];
  convertToViewportPoint(x: number, y: number): number[];
};

const clamp = (value: number, max = 1) => Math.max(0, Math.min(max, value));

export function normalizedQuad(rect: Rectangle, viewport: ViewportProjection): PdfQuad | null {
  const left = clamp(rect.left, viewport.width);
  const right = clamp(rect.right, viewport.width);
  const top = clamp(rect.top, viewport.height);
  const bottom = clamp(rect.bottom, viewport.height);
  if (right <= left || bottom <= top) return null;
  const [minX, minY, maxX, maxY] = viewport.viewBox;
  function normalize(x: number, y: number) {
    const [pdfX, pdfY] = viewport.convertToPdfPoint(x, y);
    return [clamp((pdfX - minX) / (maxX - minX)), clamp((pdfY - minY) / (maxY - minY))] as const;
  }
  return [...normalize(left, top), ...normalize(right, top), ...normalize(right, bottom), ...normalize(left, bottom)];
}

export function projectQuad(quad: PdfQuad, viewport: ViewportProjection) {
  const [minX, minY, maxX, maxY] = viewport.viewBox;
  return [0, 2, 4, 6].map(index => viewport.convertToViewportPoint(
    minX + quad[index] * (maxX - minX),
    minY + quad[index + 1] * (maxY - minY),
  ));
}
