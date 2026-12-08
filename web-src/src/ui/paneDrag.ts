/** Hit-testing of a dragged tab: the panes are dragged with pointer events (an HTML drag is never dropped in the web view). */
import type { Edge } from "../session/panes";

/** How far a pressed tab moves before it is dragged. */
export const DRAG_THRESHOLD = 5;

/** Where a dragged tab would land: at `index` of a pane's strip, at an edge of a pane, or into a pane. */
export interface DropTarget {
  pane: string;
  index?: number;
  edge?: Edge;
}

/** The drop target under the pointer: a tab or the strip of a pane, else the edge (outer 30 %) or the middle of a pane. */
export function dropTargetAt(x: number, y: number): DropTarget | undefined {
  const element = document.elementFromPoint(x, y);
  const paneElement = element?.closest<HTMLElement>("[data-pane]");
  if (!element || !paneElement) return undefined;
  const pane = paneElement.dataset.pane!;
  const tab = element.closest<HTMLElement>("[data-tab-index]");
  if (tab) return { pane, index: Number(tab.dataset.tabIndex) };
  if (element.closest(".tabs")) return { pane, index: Number.MAX_SAFE_INTEGER };
  const body = paneElement.querySelector(".pane-body")?.getBoundingClientRect();
  return { pane, edge: body ? edgeAt(x, y, body) : undefined };
}

export function edgeAt(clientX: number, clientY: number, box: { left: number; top: number; width: number; height: number }): Edge | undefined {
  const x = (clientX - box.left) / box.width;
  const y = (clientY - box.top) / box.height;
  const near = Math.min(x, 1 - x, y, 1 - y);
  if (!(near <= 0.3)) return undefined;
  if (near === x) return "left";
  if (near === 1 - x) return "right";
  return near === y ? "top" : "bottom";
}
