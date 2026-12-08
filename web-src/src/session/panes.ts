/**
 * The panes of the tool window: a tree of splits whose leaves are panes of sandbox tabs. Free of the DOM, so the
 * rules of the specification (*Panes*, *Where a new sandbox opens*, *Selection after a close*) are tested here.
 * A pane holds tab ids only; moving a tab never touches its sandbox.
 */

export type Direction = "row" | "column";
export type Edge = "left" | "right" | "top" | "bottom";

export interface Pane {
  kind: "pane";
  id: string;
  tabs: string[];
  /** The tab the pane shows. */
  shown?: string;
}

export interface Split {
  kind: "split";
  id: string;
  /** `row`: side by side; `column`: one above the other. */
  direction: Direction;
  children: Node[];
  /** The share of each child (they sum to 1); equal after a child joins or leaves. */
  sizes: number[];
}

export type Node = Pane | Split;

/** How long a clicked `+` decides where the next new tab opens. */
export const TARGET_LIFETIME_MS = 10 * 60_000;

/** The smallest share a pane keeps when a divider is dragged. */
export const MIN_SIZE = 0.1;

function equal(n: number): number[] {
  return Array.from({ length: n }, () => 1 / n);
}

/** The panes, left/top first. */
export function panesOf(node: Node): Pane[] {
  return node.kind === "pane" ? [node] : node.children.flatMap(panesOf);
}

export function paneOf(root: Node, tabId: string): Pane | undefined {
  return panesOf(root).find((pane) => pane.tabs.includes(tabId));
}

/**
 * The layout of the tool window and where the next tab opens. Mutable: the page owns one per tool window, and the
 * UI re-renders from `root` after each change.
 */
export class Panes {
  root: Node;
  private nextId = 1;
  /** The pane whose `+` was clicked last: the next new tab opens there. */
  private target?: string;
  /** When `target` was set; it is forgotten after `TARGET_LIFETIME_MS`, a start ending without a tab, or a select. */
  private targetSince = 0;
  private wasStarting = false;
  /** The pane of the most recently selected tab. */
  private lastSelected?: string;

  constructor() {
    this.root = this.pane();
  }

  private pane(tabs: string[] = []): Pane {
    return { kind: "pane", id: `p${this.nextId++}`, tabs, shown: tabs[0] };
  }

  /** `+` of a pane was clicked: a start from it (also through a dialog) opens in that pane. */
  startIn(paneId: string, now = Date.now()): void {
    this.target = paneId;
    this.targetSince = now;
  }

  /**
   * Follows the manager: new tabs join the target pane (the clicked `+`, else the pane of the most recently
   * selected tab, else the first pane), closed tabs leave (their pane shows a neighbour; an empty pane goes), and the
   * selected tab is shown in its pane.
   */
  sync(tabs: string[], selected: string | undefined, starting = false, now = Date.now()): void {
    const known = new Set(panesOf(this.root).flatMap((pane) => pane.tabs));
    for (const tab of known) if (!tabs.includes(tab)) this.remove(tab);
    const added = tabs.some((tab) => !known.has(tab));
    // a `+` whose start was cancelled or refused does not decide where a later start opens
    if ((this.wasStarting && !starting && !added) || now - this.targetSince > TARGET_LIFETIME_MS) this.target = undefined;
    this.wasStarting = starting;
    for (const tab of tabs) {
      if (known.has(tab)) continue;
      const panes = panesOf(this.root);
      const pane =
        panes.find((p) => p.id === this.target) ?? panes.find((p) => p.id === this.lastSelected) ?? panes[0];
      this.target = undefined;
      pane.tabs.push(tab);
      pane.shown = tab;
    }
    if (selected) this.select(selected);
  }

  /** The user selected a tab: a `+` clicked before no longer decides where the next tab opens. */
  userSelected(): void {
    this.target = undefined;
  }

  /** A tab was selected: its pane shows it and becomes the pane new tabs open in. */
  select(tabId: string): void {
    const pane = paneOf(this.root, tabId);
    if (!pane) return;
    pane.shown = tabId;
    this.lastSelected = pane.id;
  }

  /** The tab leaves its pane; the pane shows the neighbour, and an empty pane disappears (the last one stays). */
  remove(tabId: string): void {
    const pane = paneOf(this.root, tabId);
    if (!pane) return;
    const index = pane.tabs.indexOf(tabId);
    pane.tabs.splice(index, 1);
    if (pane.shown === tabId) pane.shown = pane.tabs[Math.min(index, pane.tabs.length - 1)];
    if (!pane.tabs.length) this.drop(pane);
  }

  /** Whether *Split Right* / *Split Down* is offered for the tab: its pane has more than one tab. */
  canSplit(tabId: string): boolean {
    return (paneOf(this.root, tabId)?.tabs.length ?? 0) > 1;
  }

  /** Whether *Unsplit* is offered: there is more than one pane. */
  canUnsplit(): boolean {
    return this.root.kind === "split";
  }

  /** *Split Right* / *Split Down*: the tab moves into a new pane beside its own. */
  split(tabId: string, direction: Direction): void {
    const pane = paneOf(this.root, tabId);
    if (!pane || !this.canSplit(tabId)) return;
    this.moveToEdge(tabId, pane.id, direction === "row" ? "right" : "bottom");
  }

  /** *Unsplit*: the tab's pane merges into its neighbour (the panes next to it in the same split). */
  unsplit(tabId: string): void {
    const pane = paneOf(this.root, tabId);
    if (!pane || this.root.kind === "pane") return;
    const parent = this.parentOf(pane.id);
    if (!parent) return;
    const index = parent.children.indexOf(pane);
    // the neighbour before it, else after it, and of that the pane nearest to this one
    const before = parent.children[index - 1];
    const into = before ? panesOf(before).at(-1)! : panesOf(parent.children[index + 1])[0];
    const wasLast = this.lastSelected === pane.id;
    into.tabs.push(...pane.tabs);
    into.shown = pane.shown ?? into.shown;
    pane.tabs = [];
    this.drop(pane);
    if (wasLast) this.lastSelected = into.id;
  }

  /** Drag and drop between the tabs of a pane: the tab moves to `index` of `paneId`. */
  moveTo(tabId: string, paneId: string, index: number): void {
    const from = paneOf(this.root, tabId);
    const to = panesOf(this.root).find((p) => p.id === paneId);
    if (!from || !to) return;
    const fromIndex = from.tabs.indexOf(tabId);
    from.tabs.splice(fromIndex, 1);
    // dropped on a tab, it takes that tab's place
    to.tabs.splice(Math.max(0, Math.min(index, to.tabs.length)), 0, tabId);
    to.shown = tabId;
    if (from !== to) {
      if (from.shown === tabId) from.shown = from.tabs[Math.min(fromIndex, from.tabs.length - 1)];
      if (!from.tabs.length) this.drop(from);
    }
  }

  /** Drag and drop on an edge of a pane: the tab moves into a new pane at that edge. */
  moveToEdge(tabId: string, paneId: string, edge: Edge): void {
    const from = paneOf(this.root, tabId);
    const target = panesOf(this.root).find((p) => p.id === paneId);
    if (!from || !target) return;
    // a pane cannot be split off itself when the tab is all it holds
    if (from === target && from.tabs.length === 1) return;
    const fromIndex = from.tabs.indexOf(tabId);
    from.tabs.splice(fromIndex, 1);
    if (from.shown === tabId) from.shown = from.tabs[Math.min(fromIndex, from.tabs.length - 1)];
    const fresh = this.pane([tabId]);
    const direction: Direction = edge === "left" || edge === "right" ? "row" : "column";
    const before = edge === "left" || edge === "top";
    const parent = this.parentOf(target.id);
    if (parent && parent.direction === direction) {
      const at = parent.children.indexOf(target) + (before ? 0 : 1);
      parent.children.splice(at, 0, fresh);
      parent.sizes = equal(parent.children.length);
    } else {
      const split: Split = {
        kind: "split",
        id: `s${this.nextId++}`,
        direction,
        children: before ? [fresh, target] : [target, fresh],
        sizes: equal(2),
      };
      this.replace(target, split);
    }
    if (!from.tabs.length) this.drop(from);
    this.lastSelected = fresh.id;
  }

  /**
   * Drags the divider after child `index` of a split by `delta` (a share of the split); no child gets below
   * `MIN_SIZE`.
   */
  resize(splitId: string, index: number, delta: number): void {
    const split = this.find(splitId);
    if (split?.kind !== "split" || index < 0 || index >= split.children.length - 1) return;
    const pair = split.sizes[index] + split.sizes[index + 1];
    const first = Math.min(pair - MIN_SIZE, Math.max(MIN_SIZE, split.sizes[index] + delta));
    split.sizes[index] = first;
    split.sizes[index + 1] = pair - first;
  }

  private find(id: string, node: Node = this.root): Node | undefined {
    if (node.id === id) return node;
    if (node.kind === "pane") return undefined;
    for (const child of node.children) {
      const found = this.find(id, child);
      if (found) return found;
    }
    return undefined;
  }

  private parentOf(id: string, node: Node = this.root): Split | undefined {
    if (node.kind === "pane") return undefined;
    if (node.children.some((c) => c.id === id)) return node;
    for (const child of node.children) {
      const found = this.parentOf(id, child);
      if (found) return found;
    }
    return undefined;
  }

  private replace(old: Node, next: Node): void {
    const parent = this.parentOf(old.id);
    if (!parent) this.root = next;
    else parent.children[parent.children.indexOf(old)] = next;
  }

  /** Removes an empty pane; a split left with one child becomes that child. */
  private drop(pane: Pane): void {
    const parent = this.parentOf(pane.id);
    if (!parent) return;
    parent.children.splice(parent.children.indexOf(pane), 1);
    parent.sizes = equal(parent.children.length);
    if (parent.children.length === 1) {
      const only = parent.children[0];
      // the same direction nested in the same direction is one split
      const grand = this.parentOf(parent.id);
      if (only.kind === "split" && grand?.direction === only.direction) {
        grand.children.splice(grand.children.indexOf(parent), 1, ...only.children);
        grand.sizes = equal(grand.children.length);
      } else {
        this.replace(parent, only);
      }
    }
    if (this.target === pane.id) this.target = undefined;
    if (this.lastSelected === pane.id) this.lastSelected = undefined;
  }
}
