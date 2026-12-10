/**
 * The terminals of the tabs: one xterm.js terminal per tab, created with the tab and kept while the tab
 * lives (a hidden tab keeps its output). Drawn on the IDE's theme variables. Not covered by the page tests:
 * jsdom cannot run xterm.js; the logic it feeds lives in the session manager.
 */
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { type IBuffer, type ILink, type ITheme, Terminal } from "@xterm/xterm";
import type { Terminals } from "../session/manager";
import { imageOf } from "./imagePaste";
import { MAC, terminalKey } from "./keys";
import { osc52 } from "./osc52";
import { PathScanner, resolvePath } from "./pathLinks";
import { type SearchDecorations, searchDecorations } from "./searchColors";
import { isWebUrl, scanUrls } from "./urlLinks";

/** What a terminal reports to the tab. */
export interface TerminalEvents {
  input(tabId: string, data: string): void;
  resize(tabId: string, cols: number, rows: number): void;
  title(tabId: string, title: string): void;
  /** A program wrote text to the clipboard (OSC 52), or text over the limit. */
  copy(tabId: string, text: string): void;
  copyTooLarge(tabId: string): void;
  /** An image was pasted into the terminal. */
  pasteImage(tabId: string, image: File): void;
  /** The sandbox's project directory, against which relative paths are resolved; undefined while unknown. */
  projectDirectory(tabId: string): string | undefined;
  /** What absolute paths are: `file`, `directory` or null (missing, or the plugin may not look). */
  pathStates(paths: string[]): Promise<(string | null)[]>;
  openPath(path: string, line?: number, column?: number): void;
  /** A web link was clicked: a URL in the output or the target of an OSC 8 hyperlink. */
  openUrl(url: string): void;
  /** ⌘F in the terminal: open the find bar. */
  find(tabId: string): void;
}

/** What the find bar searches with. */
export interface SearchOptions {
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
}

/** The current match (0-based, -1 when none is selected) and how many there are. */
export interface SearchResult {
  index: number;
  count: number;
}

/** How many logical lines before a line its link scan reads: a path wrapped in a table cell may span many. */
const LINES_BEFORE = 12;

interface Entry {
  terminal: Terminal;
  fit: FitAddon;
  search: SearchAddon;
  searchListeners: Set<(result: SearchResult) => void>;
  element?: HTMLElement;
  observer?: ResizeObserver;
}

/** The size a terminal starts with before it was ever laid out. */
const INITIAL = { cols: 120, rows: 30 };

function cssVariable(name: string, fallback: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

function theme(): ITheme {
  return {
    background: cssVariable("--openidea-bg", "#1e1f22"),
    foreground: cssVariable("--openidea-fg", "#dfe1e5"),
    cursor: cssVariable("--openidea-fg", "#dfe1e5"),
    cursorAccent: cssVariable("--openidea-bg", "#1e1f22"),
    selectionBackground: cssVariable("--openidea-bg-selected", "#2e436e"),
  };
}

export class XtermTerminals implements Terminals {
  private readonly entries = new Map<string, Entry>();
  private readonly disposed = new Set<string>();
  private decorations?: SearchDecorations;

  constructor(private readonly events: TerminalEvents) {}

  /** Shows the tab's terminal in `element` (opened there the first time) and fits it when visible. */
  attach(tabId: string, element: HTMLElement): void {
    const entry = this.entry(tabId);
    if (!entry) return;
    if (entry.element === element) {
      this.fit(entry);
      return;
    }
    entry.observer?.disconnect();
    entry.element = element;
    if (entry.terminal.element) {
      element.append(entry.terminal.element);
    } else {
      entry.terminal.open(element);
      // an image on the clipboard is pasted as its path; text goes the usual way
      (entry.terminal.element as HTMLElement | undefined)?.addEventListener(
        "paste",
        (event: ClipboardEvent) => {
          const image = imageOf(event.clipboardData);
          if (!image) return;
          event.preventDefault();
          event.stopImmediatePropagation();
          this.events.pasteImage(tabId, image);
        },
        true,
      );
    }
    entry.observer = new ResizeObserver(() => this.fit(entry));
    entry.observer.observe(element);
    this.fit(entry);
  }

  /** Whether the tab's program asked for bracketed paste. */
  bracketedPaste(tabId: string): boolean {
    return this.entries.get(tabId)?.terminal.modes.bracketedPasteMode ?? false;
  }

  /** The links of buffer line `y` (1-based): web URLs, existing files and directories, wrapped paths joined. */
  private async links(tabId: string, terminal: Terminal, y: number): Promise<ILink[] | undefined> {
    const buffer = terminal.buffer.active;
    const current = logicalLine(buffer, y - 1);
    if (!current) return undefined;
    const at = (offset: number) => {
      const cell = current.cells[Math.min(offset, current.cells.length - 1)] ?? { row: 0, col: 0 };
      return { x: cell.col + 1, y: current.startRow + cell.row + 1 };
    };
    const urls = scanUrls(current.text);
    const links: ILink[] = urls.map((u) => ({
      range: { start: at(u.start), end: at(u.end - 1) },
      text: u.url,
      decorations: { underline: true, pointerCursor: true },
      activate: () => this.events.openUrl(u.url),
    }));
    const inUrl = (start: number, end: number) => urls.some((u) => start < u.end && end > u.start);
    const directory = this.events.projectDirectory(tabId);
    if (!directory) return links.length ? links : undefined;
    // the scanner reads the lines before, so a wrapped path's first part is known
    const before: LogicalLine[] = [];
    let row = current.startRow - 1;
    while (row >= 0 && before.length < LINES_BEFORE) {
      const line = logicalLine(buffer, row);
      if (!line) break;
      before.unshift(line);
      row = line.startRow - 1;
    }
    const scanner = new PathScanner(() => terminal.cols);
    for (const line of before) scanner.scan(line.text, line.column);
    // a part of a URL is no path
    const candidates = scanner.scan(current.text, current.column).filter((c) => !inUrl(c.start, c.end));
    if (!candidates.length) return links.length ? links : undefined;
    const paths = candidates.map((c) => resolvePath(c.path, directory));
    // the web links stay when the plugin does not answer
    const states = await this.events.pathStates(paths).catch(() => paths.map(() => null));
    // a joined path that is a file wins over the token's own candidate at the same place
    const joinedStarts = new Set(candidates.filter((c, i) => c.joined && states[i] === "file").map((c) => c.start));
    candidates.forEach((candidate, i) => {
      const state = states[i];
      if (!state || (candidate.joined && state !== "file")) return;
      if (!candidate.joined && joinedStarts.has(candidate.start)) return;
      links.push({
        range: { start: at(candidate.start), end: at(Math.max(candidate.start, candidate.end - 1)) },
        text: current.text.slice(candidate.start, candidate.end),
        decorations: { underline: true, pointerCursor: true },
        activate: () => this.events.openPath(paths[i], candidate.line, candidate.column),
      });
    });
    return links.length ? links : undefined;
  }

  /** Moves the keyboard focus into the tab's terminal. */
  focus(tabId: string): void {
    this.entries.get(tabId)?.terminal.focus();
  }

  /** Follows a theme change of the IDE. */
  retheme(): void {
    this.decorations = undefined;
    for (const { terminal } of this.entries.values()) terminal.options.theme = theme();
  }

  /** Selects the next or previous match in the tab's scrollback (after the selection), highlighting every match. */
  find(tabId: string, query: string, options: SearchOptions, direction: "next" | "previous"): void {
    const entry = this.entries.get(tabId);
    if (!entry) return;
    if (!query) {
      this.clearSearch(tabId);
      return;
    }
    this.decorations ??= searchDecorations((name) => cssVariable(name, ""));
    const search = { ...options, decorations: this.decorations };
    try {
      if (direction === "next") entry.search.findNext(query, search);
      else entry.search.findPrevious(query, search);
    } catch {
      // an invalid regular expression
      this.clearSearch(tabId);
    }
  }

  /** Removes the match highlights and the selected match. */
  clearSearch(tabId: string): void {
    const entry = this.entries.get(tabId);
    if (!entry) return;
    entry.search.clearDecorations();
    entry.terminal.clearSelection();
    for (const listener of entry.searchListeners) listener({ index: -1, count: 0 });
  }

  /** Follows the tab's search results; returns the function that stops it. */
  onSearchResults(tabId: string, listener: (result: SearchResult) => void): () => void {
    const listeners = this.entries.get(tabId)?.searchListeners;
    listeners?.add(listener);
    return () => listeners?.delete(listener);
  }

  /**
   * Follows whether the tab's program draws in the alternate screen, which has no scrollback; called at once with
   * the current state. Returns the function that stops it.
   */
  onScreenChange(tabId: string, listener: (alternate: boolean) => void): () => void {
    const buffer = this.entries.get(tabId)?.terminal.buffer;
    if (!buffer) return () => {};
    listener(buffer.active.type === "alternate");
    const subscription = buffer.onBufferChange((active) => listener(active.type === "alternate"));
    return () => subscription.dispose();
  }

  /** The text selected in the tab's terminal. */
  selection(tabId: string): string {
    return this.entries.get(tabId)?.terminal.getSelection() ?? "";
  }

  write(tabId: string, data: string): void {
    this.entry(tabId)?.terminal.write(data);
  }

  reset(tabId: string): void {
    // through the write queue, after what is still queued of the old program (`reset()` would come first)
    this.entry(tabId)?.terminal.write("\u001bc");
  }

  dispose(tabId: string): void {
    const entry = this.entries.get(tabId);
    if (!entry) return;
    entry.observer?.disconnect();
    entry.terminal.dispose();
    this.entries.delete(tabId);
    this.disposed.add(tabId);
  }

  size(tabId: string): { cols: number; rows: number } {
    const terminal = this.entry(tabId)?.terminal;
    return terminal ? { cols: terminal.cols, rows: terminal.rows } : INITIAL;
  }

  /** The tab's terminal, created on first use; none for a closed tab (tab ids are never reused). */
  private entry(tabId: string): Entry | undefined {
    let entry = this.entries.get(tabId);
    if (entry || this.disposed.has(tabId)) return entry;
    const terminal = new Terminal({
      ...INITIAL,
      allowProposedApi: true,
      fontFamily: cssVariable("--openidea-font-mono", "monospace"),
      fontSize: parseInt(cssVariable("--openidea-font-size", "13px"), 10) || 13,
      scrollback: 10_000,
      theme: theme(),
      // OSC 8 hyperlinks: xterm.js's own handler would ask with `confirm` and call `window.open`, which the web
      // view does not turn into a browser window
      linkHandler: {
        activate: (_event, text) => {
          if (isWebUrl(text)) this.events.openUrl(text);
        },
        allowNonHttpProtocols: false,
      },
    });
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    terminal.loadAddon(new Unicode11Addon());
    terminal.unicode.activeVersion = "11";
    const search = new SearchAddon({ highlightLimit: 2000 });
    terminal.loadAddon(search);
    const searchListeners = new Set<(result: SearchResult) => void>();
    search.onDidChangeResults(({ resultIndex, resultCount }) => {
      for (const listener of searchListeners) listener({ index: resultIndex, count: resultCount });
    });
    terminal.attachCustomKeyEventHandler((event) => {
      const key = terminalKey(event, MAC);
      if (key.kind === "pass") return true;
      // every phase of a mapped key: else the keypress still types `\r`, and the IDE gets the ⌘ key
      event.preventDefault();
      if (event.type === "keydown") {
        if (key.kind === "send") this.events.input(tabId, key.data);
        else this.events.find(tabId);
      }
      return false;
    });
    terminal.onData((data) => this.events.input(tabId, data));
    terminal.onResize(({ cols, rows }) => this.events.resize(tabId, cols, rows));
    terminal.onTitleChange((title) => this.events.title(tabId, title));
    // OSC 52: the text goes to the host clipboard through the IDE; true: the sequence is handled
    terminal.parser.registerOscHandler(52, (data) => {
      const copy = osc52(data);
      if (copy.kind === "copy") this.events.copy(tabId, copy.text);
      else if (copy.kind === "tooLarge") this.events.copyTooLarge(tabId);
      return true;
    });
    terminal.registerLinkProvider({
      provideLinks: (y, callback) => void this.links(tabId, terminal, y).then(callback, () => callback(undefined)),
    });
    entry = { terminal, fit, search, searchListeners };
    this.entries.set(tabId, entry);
    return entry;
  }

  private fit(entry: Entry): void {
    // a hidden terminal has no size; fitting it would shrink the program's terminal to nothing
    const element = entry.element;
    if (!element || element.clientWidth === 0 || element.clientHeight === 0) return;
    entry.fit.fit();
  }
}

interface LogicalLine {
  text: string;
  startRow: number;
  /** The cell of each string unit: its row below `startRow` and its column (both 0-based). */
  cells: { row: number; col: number }[];
  /** The 1-based screen column of the character at a string index. */
  column(index: number): number;
}

/**
 * The logical line a buffer row belongs to: its soft-wrapped rows joined, with the cell of every string unit (a
 * wide character is one or two units but two cells, so a string offset is not a column).
 */
function logicalLine(buffer: IBuffer, row: number): LogicalLine | undefined {
  let start = row;
  while (start > 0 && buffer.getLine(start)?.isWrapped) start--;
  if (!buffer.getLine(start)) return undefined;
  let text = "";
  const cells: { row: number; col: number }[] = [];
  let r = start;
  for (;;) {
    const line = buffer.getLine(r);
    if (!line) break;
    const next = buffer.getLine(r + 1);
    let rowText = "";
    const rowCells: { row: number; col: number }[] = [];
    for (let x = 0; x < line.length; x++) {
      const cell = line.getCell(x);
      // the second cell of a wide character
      if (!cell || cell.getWidth() === 0) continue;
      const chars = cell.getChars() || " ";
      rowText += chars;
      for (let k = 0; k < chars.length; k++) rowCells.push({ row: r - start, col: x });
    }
    // a wrapped row keeps its trailing cells: the next row continues it
    if (!next?.isWrapped) {
      const trimmed = rowText.replace(/\s+$/u, "");
      rowCells.length = trimmed.length;
      rowText = trimmed;
    }
    text += rowText;
    cells.push(...rowCells);
    if (!next?.isWrapped) break;
    r++;
  }
  return { text, startRow: start, cells, column: (index) => (cells[index]?.col ?? index) + 1 };
}
