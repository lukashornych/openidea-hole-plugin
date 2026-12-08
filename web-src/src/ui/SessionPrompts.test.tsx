import { render } from "preact";
import { act } from "preact/test-utils";
import { describe, expect, it } from "vitest";
import { PageTrackingUi, SessionPrompts, visibleRows } from "./SessionPrompts";

const row = (id: string, searchText: string) => ({ id, title: id, prompt: "", details: "", searchText });

describe("SessionPrompts", () => {
  it("filters the sessions by the typed text", () => {
    const rows = [row("a", "fix the cart"), row("b", "write docs")];
    expect(visibleRows(rows, " Cart ")?.map((r) => r.id)).toEqual(["a"]);
    expect(visibleRows(undefined, "x")).toBeUndefined();
  });

  it("shows the popup loading, then the sessions, and answers the choice", async () => {
    const ui = new PageTrackingUi();
    const root = document.createElement("div");
    document.body.append(root);
    act(() => render(<SessionPrompts ui={ui} olderHole={{ dismiss() {}, recheck: async () => "" }} />, root));
    let popup!: ReturnType<PageTrackingUi["openSessions"]>;
    act(() => {
      popup = ui.openSessions("Start 'claude' in 'demo'");
    });
    expect(root.textContent).toContain("Loading sessions…");
    act(() => popup.offer([]));
    expect(root.textContent).toContain("No sessions found");
    act(() => popup.offer([row("6f1c2d3e-4a5b-4c6d-8e7f-001122334455", "fix")]));
    const items = root.querySelectorAll<HTMLLIElement>("li[role=option]");
    expect(items).toHaveLength(2);
    act(() => items[1].click());
    expect(await popup.answer).toEqual({ kind: "resume", sessionId: "6f1c2d3e-4a5b-4c6d-8e7f-001122334455" });
    expect(root.querySelector(".session-popup")).toBeNull();
  });

  it("cancels a question another start replaces, so that start does not wait for ever", async () => {
    const ui = new PageTrackingUi();
    const first = ui.openSessions("Start 'claude' in 'a'");
    ui.openSessions("Start 'claude' in 'b'");
    expect(await first.answer).toEqual({ kind: "cancel" });
    const consent = ui.askConsent("q", "r");
    ui.askConsent("q", "r");
    expect(await consent).toBe("cancel");
  });

  it("answers the consent question and cancels it on Escape", async () => {
    const ui = new PageTrackingUi();
    const root = document.createElement("div");
    document.body.append(root);
    act(() => render(<SessionPrompts ui={ui} olderHole={{ dismiss() {}, recheck: async () => "" }} />, root));
    let answer!: Promise<string>;
    act(() => {
      answer = ui.askConsent("Track Codex sessions in Hole sandboxes?", "reason");
    });
    const overlay = root.querySelector(".overlay")!;
    act(() => {
      overlay.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(await answer).toBe("cancel");
  });
});
