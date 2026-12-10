import { render } from "preact";
import { describe, expect, it, vi } from "vitest";
import { favouriteOf } from "../favourites/model";
import { absolutePath, startFavourite } from "../favourites/start";
import type { PluginClient } from "../host/client";
import { defaultConfig } from "../protocol";
import { prefillOf } from "./EditFavourites";

function fakeClient(overrides: Partial<PluginClient> = {}): PluginClient {
  return {
    favourites: () => Promise.resolve({ project: [], global: [] }),
    worktrees: () => Promise.resolve({ projectRoot: "/work/app", worktrees: [] }),
    projectRoot: () => Promise.resolve("/work/app"),
    dialogState: () => Promise.resolve({ origin: "tw1" }),
    origin: () => Promise.resolve("tw1"),
    pageState: () => Promise.resolve(null),
    isDirectory: () => Promise.resolve(true),
    startSandbox: vi.fn(() => Promise.resolve(true)),
    openDialog: vi.fn(() => Promise.resolve(true)),
    notify: vi.fn(),
    ...overrides,
  } as unknown as PluginClient;
}

describe("dialog states", () => {
  it("reads the prefill leniently", () => {
    const favourite = favouriteOf("Mine", "global", { ...defaultConfig(), projectPath: "/x" }, true);
    expect(prefillOf({ prefill: favourite })).toMatchObject({ name: "Mine", scope: "global", projectPath: "/x" });
    expect(prefillOf(null)).toBeUndefined();
  });
});

describe("starting a favourite", () => {
  it("resolves a stored path against the project root", () => {
    expect(absolutePath("/abs", "/work/app")).toBe("/abs");
    expect(absolutePath("sub", "/work/app")).toBe("/work/app/sub");
    expect(absolutePath(".", "/work/app")).toBe("/work/app");
    expect(absolutePath("~/x", "/work/app")).toBeUndefined();
  });

  it("starts at a stored path, or asks where when it is gone or not stored", async () => {
    const stored = favouriteOf("Here", "project", { ...defaultConfig(), projectPath: "sub" }, true);
    const client = fakeClient();
    expect(await startFavourite(client, stored, "debug", "tw1")).toBe(true);
    expect(client.startSandbox).toHaveBeenCalledWith({ ...stored.config, projectPath: "sub" }, "debug", "tw1");

    const gone = fakeClient({ isDirectory: () => Promise.resolve(false) });
    expect(await startFavourite(gone, stored, "agent")).toEqual({ favourite: stored, mode: "agent", origin: undefined });
    expect(gone.notify).toHaveBeenCalledWith(
      "warning",
      "Project path not found",
      "The project path 'sub' of favourite 'Here' does not exist; choose where to start.",
    );

    const choose = fakeClient();
    const unstored = { ...stored, projectPath: "" };
    expect(await startFavourite(choose, unstored, "agent", "tw1")).toEqual({ favourite: unstored, mode: "agent", origin: "tw1" });
    expect(choose.startSandbox).not.toHaveBeenCalled();
  });
});

describe("the Network dialog", () => {
  const file = (path: string) => ({ path, exists: true, problem: null, notWritable: null });

  it("removes what it can, tells what failed, reloads and offers the restart before editing", async () => {
    const { NetworkDialog } = await import("./NetworkDialog");
    const { act } = await import("preact/test-utils");
    const calls: string[] = [];
    const client = fakeClient({
      dialogState: () =>
        Promise.resolve({ instanceId: "r8tq2c", projectDirectory: "/work/app", agentSpec: "claude", folder: "app", unrestricted: false }),
      modify: vi.fn((operation: string) => {
        calls.push(`modify ${operation}`);
        if (operation === "remove") return Promise.resolve({ failure: { failure: "notRunning", message: "not running" } });
        return Promise.resolve({
          entries: [
            { entry: "a.example.com:80,443", source: "runtime" },
            { entry: "b.example.com:80,443", source: "settings" },
          ],
          blocked: [],
        });
      }),
      networkFiles: () =>
        Promise.resolve({
          global: file("/home/user/.hole/settings.json"),
          project: file("/work/app/.hole/settings.json"),
          globalEntries: ["b.example.com:80,443"],
          projectEntries: [],
          profileEntries: [],
        }),
      editEntries: vi.fn(() => {
        calls.push("editEntries");
        return Promise.resolve(undefined);
      }),
      offerRestartOnClose: vi.fn(() => {
        calls.push("offer");
        return Promise.resolve();
      }),
      savePageState: vi.fn(() => Promise.resolve()),
    } as unknown as Partial<PluginClient>);
    const root = document.createElement("div");
    document.body.append(root);
    const settle = () => act(() => new Promise((r) => setTimeout(r)));
    act(() => render(<NetworkDialog client={client} close={() => {}} />, root));
    await settle();
    const rows = root.querySelectorAll<HTMLTableRowElement>("tbody tr");
    expect(rows).toHaveLength(2);
    act(() => rows[0].click());
    act(() => {
      rows[1].dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    });
    // the list scrolls under its actions, which stay; the IDE's title bar and Close are the dialog's only ones
    const toolbar = root.querySelector(".table-panel > .toolbar")!;
    expect(toolbar.closest(".scroll")).toBeNull();
    expect(root.querySelector(".table-panel > .scroll table")).not.toBeNull();
    expect([...root.querySelectorAll("button")].some((b) => b.textContent === "Close")).toBe(false);
    expect(root.querySelector(".dialog-title")).toBeNull();
    expect(root.querySelector(".context")?.textContent).toBe("app · claude · r8tq2c");
    act(() => toolbar.querySelector<HTMLButtonElement>('[aria-label="Remove"]')!.click());
    calls.length = 0;
    const confirm = [...root.querySelectorAll<HTMLButtonElement>(".dialog button")].find((b) => b.textContent === "Remove")!;
    act(() => confirm.click());
    await settle();
    expect(calls.indexOf("offer")).toBeLessThan(calls.indexOf("editEntries"));
    expect(calls).toContain("modify list");
    expect(root.textContent).toContain("not running");
    expect(client.savePageState).toHaveBeenCalledWith("network/r8tq2c", ["b.example.com:80,443"]);
  });
});

describe("the Send to Agent dialog", () => {
  const references = [{ file: "/work/app/src/main.rs", firstLine: 12, lastLine: 18 }];
  const state = {
    origin: "tw1",
    references,
    targets: [
      { instanceId: "aaaaaa", label: "claude · aaaaaa — app", projectDirectory: "/work/app" },
      { instanceId: "bbbbbb", label: "codex · bbbbbb — lib", projectDirectory: "/work/lib" },
    ],
    selected: "bbbbbb",
  };

  async function open(sendNote = vi.fn(() => Promise.resolve(true)), dialogState: unknown = state) {
    const { SendNoteDialog } = await import("./SendNoteDialog");
    const { act } = await import("preact/test-utils");
    const client = fakeClient({ dialogState: () => Promise.resolve(dialogState), sendNote } as unknown as Partial<PluginClient>);
    const close = vi.fn();
    const root = document.createElement("div");
    document.body.append(root);
    act(() => render(<SendNoteDialog client={client} close={close} />, root));
    await act(() => new Promise((r) => setTimeout(r)));
    return { root, close, sendNote, act };
  }

  it("shows the reference for the preselected sandbox and sends on Ctrl+Enter", async () => {
    const { root, close, sendNote, act } = await open();
    const select = root.querySelector("select")!;
    expect(select.value).toBe("bbbbbb");
    expect(root.querySelector<HTMLInputElement>("input[readonly]")!.value).toBe("@/work/app/src/main.rs:12-18");
    act(() => {
      select.value = "aaaaaa";
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(root.querySelector<HTMLInputElement>("input[readonly]")!.value).toBe("@src/main.rs:12-18");
    const textarea = root.querySelector("textarea")!;
    expect(textarea.maxLength).toBe(8192);
    act(() => {
      textarea.value = "Why?";
      textarea.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(document.activeElement).toBe(textarea);
    await act(async () => {
      textarea.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, bubbles: true }));
      textarea.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, bubbles: true }));
      textarea.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true, repeat: true, bubbles: true }));
      await new Promise((r) => setTimeout(r));
    });
    expect(sendNote).toHaveBeenCalledTimes(1);
    expect(sendNote).toHaveBeenCalledWith("tw1", "aaaaaa", references, "Why?");
    expect(close).toHaveBeenCalled();
  });

  it("sends an empty note and stays open when the send failed", async () => {
    const { root, close, sendNote, act } = await open(vi.fn(() => Promise.resolve(false)));
    expect([...root.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Send"]);
    const send = [...root.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Send")!;
    await act(async () => {
      send.click();
      await new Promise((r) => setTimeout(r));
    });
    expect(sendNote).toHaveBeenCalledWith("tw1", "bbbbbb", references, "");
    expect(close).not.toHaveBeenCalled();
    await act(async () => {
      send.click();
      await new Promise((r) => setTimeout(r));
    });
    expect(sendNote).toHaveBeenCalledTimes(2);
  });

  it("sends nothing when no agent runs", async () => {
    const { root, sendNote } = await open(undefined, { ...state, targets: [], selected: "" });
    expect(root.textContent).toContain("No agent is running");
    expect(root.querySelector("select")).toBeNull();
    expect(root.querySelector("textarea")!.disabled).toBe(true);
    expect(root.querySelector<HTMLInputElement>("input[readonly]")!.value).toBe("@/work/app/src/main.rs:12-18");
    const send = [...root.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Send")!;
    expect(send.disabled).toBe(true);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true }));
    expect(sendNote).not.toHaveBeenCalled();
  });

  it("lists the files of the Project view, one per line", async () => {
    const files = [{ file: "/work/app/src/main.rs" }, { file: "/work/app/docs/" }, { file: "/work/app/" }];
    const { root, sendNote, act } = await open(undefined, { ...state, references: files, selected: "aaaaaa" });
    expect(root.querySelector("input[readonly]")).toBeNull();
    expect(root.querySelector<HTMLTextAreaElement>("textarea[readonly]")!.value).toBe("@src/main.rs\n@docs/\n@./");
    const note = root.querySelector<HTMLTextAreaElement>("textarea:not([readonly])")!;
    expect(note.placeholder).toContain("these files");
    expect(document.activeElement).toBe(note);
    await act(async () => {
      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", ctrlKey: true }));
      await new Promise((r) => setTimeout(r));
    });
    expect(sendNote).toHaveBeenCalledWith("tw1", "aaaaaa", files, "");
  });

  it("says when its state is gone", async () => {
    const { root } = await open(undefined, null);
    expect(root.textContent).toContain("no longer available");
  });
});
