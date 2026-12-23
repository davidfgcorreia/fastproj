/** How well a name fits what was typed. Lower is better, and undefined does not fit. */
export function fit(text: string, words: string[]): number | undefined {
  const lower = text.toLowerCase();
  let sum = 0;
  for (const word of words) {
    const at = lower.indexOf(word);
    if (at < 0) return undefined;
    // The start of a word counts more than its middle.
    sum += at === 0 ? 0 : /[^a-z0-9]/.test(lower[at - 1] ?? "") || /[A-Z]/.test(text[at] ?? "") ? 1 : 3;
  }
  return sum + text.length / 100;
}

/** People write "delete an item". Code has no word for "an". */
const SMALL = new Set(["a", "an", "the", "of", "to", "in", "on", "for", "my"]);
/** What somebody looks for, without small words, unless there is nothing else yet. */
export function wordsOf(text: string): string[] {
  const all = text.toLowerCase().split(/\s+/).filter(Boolean);
  const said = all.filter((word) => !SMALL.has(word));
  return said.length > 0 ? said : all;
}
