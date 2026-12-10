/**
 * Web links in the terminal output: `http://` and `https://` URLs in a line (soft-wrapped rows joined). A URL the
 * program broke over lines itself is linked up to the break only.
 */

/** Up to whitespace, quotes, angle brackets or a box-drawing character (a table border). */
const URL = /\bhttps?:\/\/[^\s"'`<>─-╿]+/giu;
/** Characters that end a sentence or a quote, never the last character of a URL worth opening. */
const TRAILING = /[.,;:!?*]+$/u;
const PAIRS: Record<string, string> = { ")": "(", "]": "[", "}": "{" };
/** Longer lines are not real terminal output lines; longer URLs are not opened. */
const MAX_LINE_LENGTH = 4_096;
export const MAX_URL_LENGTH = 2_048;

export interface UrlCandidate {
  url: string;
  /** Offsets of the link in the line. */
  start: number;
  end: number;
}

/** The URLs of a line. */
export function scanUrls(line: string): UrlCandidate[] {
  if (line.length > MAX_LINE_LENGTH) return [];
  const candidates: UrlCandidate[] = [];
  for (const match of line.matchAll(URL)) {
    const url = trim(match[0]);
    // nothing after the scheme
    if (/^https?:\/\/$/iu.test(url) || url.length > MAX_URL_LENGTH) continue;
    const start = match.index ?? 0;
    candidates.push({ url, start, end: start + url.length });
  }
  return candidates;
}

/** Without the punctuation that follows it in prose: a full stop, a closing bracket it does not open. */
function trim(url: string): string {
  for (;;) {
    const before = url;
    url = url.replace(TRAILING, "");
    const last = url.at(-1);
    if (last && PAIRS[last] && count(url, last) > count(url, PAIRS[last])) url = url.slice(0, -1);
    if (url === before) return url;
  }
}

function count(text: string, c: string): number {
  return text.split(c).length - 1;
}

/** Whether `text` is a URL the plugin may hand to the browser (also for OSC 8 links, whose target is not shown). */
export function isWebUrl(text: string): boolean {
  return /^https?:\/\/[^\s]+$/iu.test(text) && text.length <= MAX_URL_LENGTH;
}
