export function buildTextMatches(term: string) {
  const literal = term.trim().split(/\s+/u)
    .map(part => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("\\s+");
  const expression = new RegExp(literal, "giu");
  return function* (text: string) {
    if (!literal) return;
    for (const match of text.matchAll(expression)) {
      yield { start: match.index, end: match.index + match[0].length };
    }
  };
}

export function matchExcerpt(text: string, { start, end }: { start: number; end: number }) {
  const before = Math.max(0, start - 38);
  const after = Math.min(text.length, end + 56);
  const excerpt = text.slice(before, after).replace(/\s+/gu, " ").trim();
  return (before ? "…" : "") + excerpt + (after < text.length ? "…" : "");
}
