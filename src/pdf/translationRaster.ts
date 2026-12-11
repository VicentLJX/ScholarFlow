export type PixelBox = { left: number; top: number; right: number; bottom: number };

export function overlaps(a: PixelBox, b: PixelBox) {
  return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
}

/** Reads the blank space around a text strip. Rejects borders or strokes crossing the strip. */
export function safeTextBackground({ data, width, height }: {
  data: Uint8ClampedArray;
  width: number;
  height: number;
}): [number, number, number] | null {
  if (width < 8 || height < 8) return null;
  const candidates = new Map<string, { rgb: [number, number, number]; count: number }>();
  let samples = 0;
  function sample(x: number, y: number) {
    const offset = (y * width + x) * 4;
    samples++;
    if (data[offset + 3] < 250) return;
    const rgb: [number, number, number] = [data[offset], data[offset + 1], data[offset + 2]];
    const key = rgb.join(",");
    const candidate = candidates.get(key);
    if (candidate) candidate.count++;
    else candidates.set(key, { rgb, count: 1 });
  }
  for (let x = 0; x < width; x += 3) { sample(x, 0); sample(x, height - 1); }
  for (let y = 0; y < height; y += 3) { sample(0, y); sample(width - 1, y); }
  let paper: { rgb: [number, number, number]; count: number } | undefined;
  for (const candidate of candidates.values()) {
    if (!paper || candidate.count > paper.count) paper = candidate;
  }
  if (!paper || paper.count / samples < 0.87 || Math.min(...paper.rgb) < 208) return null;

  const [r, g, b] = paper.rgb;
  const vertical = new Uint32Array(width);
  for (let y = 0; y < height; y++) {
    let horizontal = 0;
    for (let x = 0; x < width; x++) {
      const p = (y * width + x) * 4;
      const ink = data[p] < r - 45 && data[p + 1] < g - 45 && data[p + 2] < b - 45;
      if (!ink) {
        horizontal = 0;
        vertical[x] = 0;
        continue;
      }
      horizontal++;
      vertical[x]++;
      if (horizontal >= Math.max(12, width * 0.72) || vertical[x] >= height - 1) return null;
    }
  }
  return paper.rgb;
}
