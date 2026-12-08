import { describe, expect, it } from "vitest";
import { type Node, Panes, paneOf, panesOf } from "./panes";

function shape(node: Node): unknown {
  return node.kind === "pane" ? node.tabs.join(",") : { [node.direction]: node.children.map(shape) };
}

describe("Panes", () => {
  it("opens new tabs in the clicked +, else in the pane of the last selected tab, else the first", () => {
    const panes = new Panes();
    panes.sync(["1", "2"], "2");
    panes.split("2", "row");
    expect(shape(panes.root)).toEqual({ row: ["1", "2"] });
    const [left, right] = panesOf(panes.root);
    panes.sync(["1", "2", "3"], "2");
    expect(right.tabs).toEqual(["2", "3"]);
    panes.startIn(left.id);
    panes.sync(["1", "2", "3", "4"], "4");
    expect(left.tabs).toEqual(["1", "4"]);
    // the + counts once
    panes.sync(["1", "2", "3", "4", "5"], "5");
    expect(left.tabs).toEqual(["1", "4", "5"]);
  });

  it("splits only a pane with more than one tab, nests, and unsplits into the neighbour", () => {
    const panes = new Panes();
    panes.sync(["1"], "1");
    expect(panes.canSplit("1")).toBe(false);
    panes.split("1", "row");
    expect(shape(panes.root)).toBe("1");
    panes.sync(["1", "2", "3"], "3");
    panes.split("3", "row");
    panes.split("2", "column");
    expect(shape(panes.root)).toEqual({ row: [{ column: ["1", "2"] }, "3"] });
    expect(panes.canUnsplit()).toBe(true);
    panes.unsplit("2");
    expect(shape(panes.root)).toEqual({ row: ["1,2", "3"] });
    panes.unsplit("3");
    expect(shape(panes.root)).toBe("1,2,3");
    expect(panes.canUnsplit()).toBe(false);
  });

  it("removes a closed tab, shows its neighbour, and drops an empty pane", () => {
    const panes = new Panes();
    panes.sync(["1", "2", "3"], "2");
    panes.remove("2");
    expect(paneOf(panes.root, "3")?.shown).toBe("3");
    panes.split("3", "row");
    panes.sync(["1"], "1");
    expect(shape(panes.root)).toBe("1");
    panes.sync([], undefined);
    expect(shape(panes.root)).toBe("");
  });

  it("moves a tab between panes and to the edges of a pane", () => {
    const panes = new Panes();
    panes.sync(["1", "2", "3"], "1");
    const first = panesOf(panes.root)[0];
    panes.moveToEdge("3", first.id, "top");
    expect(shape(panes.root)).toEqual({ column: ["3", "1,2"] });
    panes.moveToEdge("2", first.id, "bottom");
    expect(shape(panes.root)).toEqual({ column: ["3", "1", "2"] });
    const top = panesOf(panes.root)[0];
    panes.moveTo("2", top.id, 0);
    expect(shape(panes.root)).toEqual({ column: ["2,3", "1"] });
    panes.moveTo("3", top.id, 0);
    expect(shape(panes.root)).toEqual({ column: ["3,2", "1"] });
    // a lone tab dropped on its own pane's edge stays
    const bottom = panesOf(panes.root)[1];
    panes.moveToEdge("1", bottom.id, "right");
    expect(shape(panes.root)).toEqual({ column: ["3,2", "1"] });
    panes.moveTo("1", top.id, 2);
    expect(shape(panes.root)).toBe("3,2,1");
  });

  it("resizes the panes of a split by its divider, keeping each above the minimum", () => {
    const panes = new Panes();
    panes.sync(["1", "2"], "1");
    panes.split("2", "row");
    const split = panes.root as Extract<Node, { kind: "split" }>;
    panes.resize(split.id, 0, 0.2);
    expect(split.sizes[0]).toBeCloseTo(0.7);
    panes.resize(split.id, 0, 0.9);
    expect(split.sizes).toEqual([0.9, expect.closeTo(0.1)]);
    panes.sync(["1", "2", "3"], "2");
    panes.split("3", "row");
    expect(split.sizes).toEqual([1 / 3, 1 / 3, 1 / 3]);
  });

  it("unsplits into the neighbour before, else after, and flattens a split left in the same direction", () => {
    const panes = new Panes();
    panes.sync(["1", "2", "3"], "1");
    panes.split("2", "row");
    panes.split("3", "row");
    expect(shape(panes.root)).toEqual({ row: ["1", "3", "2"] });
    panes.unsplit("2");
    expect(shape(panes.root)).toEqual({ row: ["1", "3,2"] });
    panes.unsplit("1");
    expect(shape(panes.root)).toBe("3,2,1");

    const nested = new Panes();
    nested.sync(["a", "b", "c", "d"], "a");
    const at = (tab: string) => paneOf(nested.root, tab)!.id;
    nested.moveToEdge("b", at("a"), "right");
    nested.moveToEdge("c", at("b"), "bottom");
    nested.moveToEdge("d", at("c"), "right");
    expect(shape(nested.root)).toEqual({ row: ["a", { column: ["b", { row: ["c", "d"] }] }] });
    // the column keeps one child, a row inside a row: one row
    nested.remove("b");
    expect(shape(nested.root)).toEqual({ row: ["a", "c", "d"] });
    expect((nested.root as Extract<Node, { kind: "split" }>).sizes).toHaveLength(3);
  });

  it("forgets a clicked + whose start was cancelled or refused, or after a select", () => {
    const panes = new Panes();
    panes.sync(["1", "2"], "1");
    panes.split("2", "row");
    const [left, right] = panesOf(panes.root);
    panes.select("2");
    panes.startIn(left.id);
    panes.sync(["1", "2"], "2", true);
    panes.sync(["1", "2"], "2", false);
    panes.sync(["1", "2", "3"], "3");
    expect(right.tabs).toEqual(["2", "3"]);
    panes.startIn(left.id);
    panes.userSelected();
    panes.sync(["1", "2", "3", "4"], "4");
    expect(right.tabs).toEqual(["2", "3", "4"]);
    panes.startIn(left.id, 0);
    panes.sync(["1", "2", "3", "4", "5"], "5", false, 11 * 60_000);
    expect(right.tabs).toEqual(["2", "3", "4", "5"]);
  });

  it("puts a tab dropped on another tab in that tab's place", () => {
    const panes = new Panes();
    panes.sync(["1", "2", "3"], "1");
    const pane = panesOf(panes.root)[0];
    panes.moveTo("1", pane.id, 1);
    expect(pane.tabs).toEqual(["2", "1", "3"]);
    panes.moveTo("3", pane.id, 0);
    expect(pane.tabs).toEqual(["3", "2", "1"]);
  });
});
