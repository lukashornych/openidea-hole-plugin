/**
 * The terminals of the tabs: one xterm.js terminal per tab, created with the tab and kept while the tab
 * lives (a hidden tab keeps its output). Drawn on the IDE's theme variables. Not covered by the page tests:
 * jsdom cannot run xterm.js; the logic it feeds lives in the session manager.
 */
import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { type ITheme, Terminal } from "@xterm/xterm";
import type { Terminals } from "../session/manager";

/** What a terminal reports to the tab. */
export interface TerminalEvents {
  input(tabId: string, data: string): void;
  resize(tabId: string, cols: number, rows: number): void;
  title(tabId: string, title: string): void;
}

interface Entry {
  terminal: Terminal;
  fit: FitAddon;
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
    }
    entry.observer = new ResizeObserver(() => this.fit(entry));
    entry.observer.observe(element);
    this.fit(entry);
  }

  /** Moves the keyboard focus into the tab's terminal. */
  focus(tabId: string): void {
    this.entries.get(tabId)?.terminal.focus();
  }

  /** Follows a theme change of the IDE. */
  retheme(): void {
    for (const { terminal } of this.entries.values()) terminal.options.theme = theme();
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
    });
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    terminal.loadAddon(new Unicode11Addon());
    terminal.unicode.activeVersion = "11";
    terminal.onData((data) => this.events.input(tabId, data));
    terminal.onResize(({ cols, rows }) => this.events.resize(tabId, cols, rows));
    terminal.onTitleChange((title) => this.events.title(tabId, title));
    entry = { terminal, fit };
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
