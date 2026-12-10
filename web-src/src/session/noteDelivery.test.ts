import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TabView } from "./manager";
import { ENTER_DELAY_MS, NoteDelivery, type NoteDeliveryDeps } from "./noteDelivery";
import { tabView } from "./testing";

const reference = { file: "/home/user/demo/src/main.rs", firstLine: 12, lastLine: 18 };
const references = [reference];

function setup(views: TabView[], bracketed = true) {
  let tabs = views;
  const deps = {
    origin: "tw1",
    views: () => tabs,
    selected: () => "2",
    select: vi.fn(),
    input: vi.fn(),
    bracketedPaste: vi.fn(() => bracketed),
    openDialog: vi.fn(() => Promise.resolve(true)),
    projectRoot: vi.fn(() => Promise.resolve<string | null>("/home/user/demo")),
    notify: vi.fn(),
  } satisfies NoteDeliveryDeps;
  return { deps, delivery: new NoteDelivery(deps), setTabs: (next: TabView[]) => (tabs = next) };
}

describe("note delivery", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("opens the dialog in the window of the file's project, with its running agents", async () => {
    const { deps, delivery } = setup([tabView("1", "aaaaaa"), tabView("2", "bbbbbb"), tabView("3", "cccccc", { mode: "debug" })]);
    await delivery.onNoteRequested("/home/user/other", "tw1", references);
    expect(deps.openDialog).not.toHaveBeenCalled();
    await delivery.onNoteRequested("/home/user/demo/", "tw9", references);
    expect(deps.openDialog).toHaveBeenCalledWith("send-note", {
      origin: "tw1",
      references,
      selected: "bbbbbb",
      targets: [expect.objectContaining({ instanceId: "aaaaaa" }), expect.objectContaining({ instanceId: "bbbbbb" })],
    });
  });

  it("takes a file outside every project when it was used last, or when none was", async () => {
    const { deps, delivery } = setup([tabView("1", "aaaaaa")]);
    await delivery.onNoteRequested(null, "tw9", references);
    expect(deps.openDialog).not.toHaveBeenCalled();
    await delivery.onNoteRequested(null, "tw1", references);
    await delivery.onNoteRequested(null, null, references);
    expect(deps.openDialog).toHaveBeenCalledTimes(2);
    expect(deps.projectRoot).not.toHaveBeenCalled();
  });

  it("opens the dialog without a sandbox to choose when no agent runs", async () => {
    const { deps, delivery } = setup([tabView("1", "aaaaaa", { state: "starting" })]);
    await delivery.onNoteRequested("/home/user/demo", "tw1", references);
    expect(deps.openDialog).toHaveBeenCalledWith("send-note", { origin: "tw1", references, targets: [], selected: "" });
  });

  it("types the note into the right tab, then Enter", async () => {
    const { deps, delivery } = setup([tabView("1", "aaaaaa"), tabView("2", "bbbbbb")]);
    const done = delivery.deliver("tw1", "bbbbbb", references, "Why?");
    expect(deps.input).toHaveBeenCalledTimes(1);
    expect(deps.input).toHaveBeenCalledWith("2", "\u001b[200~@src/main.rs:12-18\nWhy?\u001b[201~");
    expect(deps.select).toHaveBeenCalledWith("2");
    await vi.advanceTimersByTimeAsync(ENTER_DELAY_MS);
    await done;
    expect(deps.input).toHaveBeenLastCalledWith("2", "\r");
    expect(deps.notify).not.toHaveBeenCalled();
  });

  it("ignores another window's note", async () => {
    const { deps, delivery } = setup([tabView("1", "aaaaaa")]);
    await delivery.deliver("tw9", "aaaaaa", references, "x");
    expect(deps.input).not.toHaveBeenCalled();
    expect(deps.notify).not.toHaveBeenCalled();
  });

  it("refuses an ended sandbox and an agent not ready for input", async () => {
    const ended = setup([tabView("1", "aaaaaa", { state: "exited" })]);
    await ended.delivery.deliver("tw1", "aaaaaa", references, "x");
    expect(ended.deps.input).not.toHaveBeenCalled();
    expect(ended.deps.notify).toHaveBeenCalledWith("warning", "Note not sent", "The sandbox aaaaaa is no longer running.");

    const busy = setup([tabView("1", "aaaaaa")], false);
    await busy.delivery.deliver("tw1", "aaaaaa", references, "x");
    expect(busy.deps.input).not.toHaveBeenCalled();
    expect(busy.deps.notify).toHaveBeenCalledWith("warning", "Note not sent", "The agent in aaaaaa is not ready for input.");
  });

  it("presses no Enter when the tab restarted meanwhile", async () => {
    const { deps, delivery, setTabs } = setup([tabView("1", "aaaaaa")]);
    const done = delivery.deliver("tw1", "aaaaaa", references, "x");
    setTabs([tabView("1", "zzzzzz")]);
    await vi.advanceTimersByTimeAsync(ENTER_DELAY_MS);
    await done;
    expect(deps.input).toHaveBeenCalledTimes(1);
  });
});
