/**
 * File path links in the terminal output, with Claude Code's wrapped paths joined (a long path broken
 * mid-word over two lines, or inside a table cell). A port of the IntelliJ plugin's `SandboxPathFilter`: lines
 * are scanned in order, and a path token that ends a line (or a cell) close to its right edge is remembered as
 * a fragment the first token of a following line (or of the cell at the same position) may continue.
 *
 * Whether a candidate exists is asked afterwards (the page cannot look at files): a candidate is linked only
 * when it is an existing file or directory, a joined one only when it is a file.
 */

/**
 * A path not preceded by a path character (so a token is never split, and neither the host of a URL nor a `~/`
 * or `$HOME/` path is taken for one), then an optional `:line` and `:column`. The last character is never a dot,
 * so a path that ends a sentence keeps out the full stop.
 */
const PATH = /(?<![\p{L}\p{N}_.@+/~$-])((?:\/|\.\.?\/)?(?:[\p{L}\p{N}_.@+-]+\/)*[\p{L}\p{N}_.@+-]*[\p{L}\p{N}_@+-])(?::(\d+)(?::(\d+))?)?/gu;
/** A version, IP address or number, never a file name worth a lookup. */
const NUMBER = /^[\d.]+$/;
/** Longer lines are not real terminal output lines. */
const MAX_LINE_LENGTH = 4_096;
/** How far from the right edge a line may end and still count as wrapped. */
const EDGE_SLACK = 8;
/** How many further lines may come before the line continuing a fragment. */
const FRAGMENT_LIFETIME = 2;
/** The spaces the agent leaves between a cell's text and its right border. */
const CELL_PADDING = 1;
/** How far from the padding of its right border a cell's text may end and still count as wrapped. */
const CELL_SLACK = 1;
const CELL_BORDER = "│";
/** The corners and joints of a horizontal rule, which ends a table row. */
const TABLE_RULE = "┌┐├┤└┘┬┼┴";
/** The key of the whole line, as opposed to the cells of a table line, numbered from 0. */
const LINE = -1;

/** A path in a line worth asking about. */
export interface Candidate {
  /** As printed (and joined with the fragment it continues); relative paths are resolved by the caller. */
  path: string;
  /** Offsets of the link in the line. */
  start: number;
  end: number;
  /** 1-based, when the path has a `:line` (and `:column`) suffix. */
  line?: number;
  column?: number;
  /** The continuation of a wrapped path: linked only when the joined path is a file. */
  joined: boolean;
}

interface Box {
  key: number;
  start: number;
  end: number;
}

interface Fragment {
  text: string;
  age: number;
}

export class PathScanner {
  private fragments = new Map<number, Fragment>();
  private columnOf?: (index: number) => number;

  /** @param columns the terminal's width, 0 when unknown (then no plain line counts as wrapped) */
  constructor(private readonly columns: () => number) {}

  /**
   * The candidates of the next line. `columnOf(i)` is the 1-based screen column of the character at string index
   * `i` (a wide character takes two columns, so the index alone does not tell); by default the index counts.
   */
  scan(line: string, columnOf?: (index: number) => number): Candidate[] {
    this.columnOf = columnOf;
    const candidates: Candidate[] = [];
    if (line.length > MAX_LINE_LENGTH) return candidates;
    const text = line.replace(/\s+$/u, "");
    const boxes = boxesOf(text);
    if (!boxes.length) {
      // a table rule: a new table row starts, cells of the previous one cannot continue
      for (const key of [...this.fragments.keys()]) if (key !== LINE) this.fragments.delete(key);
    }
    const next = new Map<number, Fragment>();
    for (const match of text.matchAll(PATH)) {
      const start = match.index ?? 0;
      const path = match[1];
      const end = start + match[0].length;
      const box = boxes.find((b) => start >= b.start && start < b.end);
      const position = { line: number(match[2]), column: number(match[3]) };
      if (box) {
        // only the first token of a box continues the fragment of the box before it
        const pending = text.slice(box.start, start).trim() === "" ? this.fragments.get(box.key) : undefined;
        // the joined path is linked only when it is a file, so the token keeps its own candidate, and the
        // fragment stays until it ages out (a line in between may start with any word)
        if (pending) candidates.push({ path: pending.text + path, start, end, ...position, joined: true });
        const fragment = this.fragmentEndingAt(text, box, start, start + path.length, match[2] !== undefined, path, pending);
        if (fragment) next.set(box.key, { text: fragment, age: 0 });
      }
      // a bare word is not worth a file lookup
      if ((!path.includes("/") && !path.includes(".")) || NUMBER.test(path)) continue;
      candidates.push({ path, start, end, ...position, joined: false });
    }
    for (const [key, fragment] of [...this.fragments]) {
      if (++fragment.age > FRAGMENT_LIFETIME) this.fragments.delete(key);
    }
    for (const [key, fragment] of next) this.fragments.set(key, fragment);
    return candidates;
  }

  /**
   * The path token at `start`, as printed and after the fragment it continues, when it ends the box at its
   * right edge and so may continue in a following box; undefined otherwise.
   */
  private fragmentEndingAt(
    text: string,
    box: Box,
    start: number,
    pathEnd: number,
    hasLine: boolean,
    path: string,
    pending: Fragment | undefined,
  ): string | undefined {
    const textEnd = textEndOf(text, box);
    // a line number ends the path
    if (hasLine || !this.endsAtEdge(text, pathEnd, textEnd, box)) return undefined;
    const fragment = (pending?.text ?? "") + text.slice(start, textEnd);
    // the last word of wrapped prose is no fragment worth a file lookup
    return fragment.includes("/") && path ? fragment : undefined;
  }

  private endsAtEdge(text: string, end: number, textEnd: number, box: Box): boolean {
    // the text may break after the token's last character the pattern leaves out, a dot or a slash
    for (let i = end; i < textEnd; i++) if (text[i] !== "." && text[i] !== "/") return false;
    if (box.key !== LINE) return textEnd >= box.end - CELL_PADDING - CELL_SLACK;
    const width = this.columns();
    if (width <= 0) return false;
    // the text of soft-wrapped lines is joined, so the column is the one in the last screen line
    const column = this.columnOf ? this.columnOf(textEnd - 1) : ((textEnd - 1) % width) + 1;
    return column >= width - EDGE_SLACK;
  }
}

function number(value: string | undefined): number | undefined {
  if (value === undefined) return undefined;
  const n = Number.parseInt(value, 10);
  return Number.isSafeInteger(n) && n > 0 ? n : undefined;
}

/** The cells of a table line, the whole line when it is no table line, or nothing for a table rule. */
function boxesOf(text: string): Box[] {
  const cells: Box[] = [];
  let left = text.indexOf(CELL_BORDER);
  while (left >= 0) {
    const right = text.indexOf(CELL_BORDER, left + 1);
    if (right < 0) break;
    cells.push({ key: cells.length, start: left + 1, end: right });
    left = right;
  }
  if (cells.length) return cells;
  return isTableRule(text) ? [] : [{ key: LINE, start: 0, end: text.length }];
}

/** Whether the line is a horizontal rule of a table, not text drawn with the same characters such as a tree. */
function isTableRule(text: string): boolean {
  let joint = false;
  for (const c of text) {
    if (/[\p{L}\p{N}]/u.test(c)) return false;
    joint ||= TABLE_RULE.includes(c);
  }
  return joint;
}

function textEndOf(text: string, box: Box): number {
  let end = box.end;
  while (end > box.start && /\s/.test(text[end - 1])) end--;
  return end;
}

/** A path as the sandbox's project directory resolves it: absolute as it is, relative against the directory. */
export function resolvePath(path: string, projectDirectory: string): string {
  const absolute = path.startsWith("/") ? path : `${projectDirectory.replace(/\/$/, "")}/${path}`;
  const parts: string[] = [];
  for (const part of absolute.split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") parts.pop();
    else parts.push(part);
  }
  return `/${parts.join("/")}`;
}
