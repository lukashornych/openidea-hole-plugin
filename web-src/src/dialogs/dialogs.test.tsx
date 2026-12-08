import { render } from "preact";
import { afterEach, describe, expect, it, vi } from "vitest";
import { favouriteOf } from "../favourites/model";
import { absolutePath, startFavourite } from "../favourites/start";
import type { PluginClient } from "../host/client";
import { defaultConfig } from "../protocol";
import { prefillOf } from "./EditFavourites";
import { FavouritesPopup } from "./FavouritesPopup";
import { locationStateOf } from "./LocationsPopup";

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
  it("reads the prefill and the location state leniently", () => {
    const favourite = favouriteOf("Mine", "global", { ...defaultConfig(), projectPath: "/x" }, true);
    expect(prefillOf({ prefill: favourite })).toMatchObject({ name: "Mine", scope: "global", projectPath: "/x" });
    expect(prefillOf(null)).toBeUndefined();
    expect(locationStateOf({ favourite, mode: "debug" })).toMatchObject({ mode: "debug", favourite: { name: "Mine" } });
    expect(locationStateOf({ mode: "agent" })).toBeUndefined();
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
    await startFavourite(client, stored, "debug", "tw1");
    expect(client.startSandbox).toHaveBeenCalledWith({ ...stored.config, projectPath: "sub" }, "debug", "tw1");

    const gone = fakeClient({ isDirectory: () => Promise.resolve(false) });
    await startFavourite(gone, stored, "agent");
    expect(gone.notify).toHaveBeenCalledWith(
      "warning",
      "Project path not found",
      "The project path 'sub' of favourite 'Here' does not exist; choose where to start.",
    );
    expect(gone.openDialog).toHaveBeenCalledWith("locations", { favourite: stored, mode: "agent", origin: undefined });

    const choose = fakeClient();
    await startFavourite(choose, { ...stored, projectPath: "" }, "agent");
    expect(choose.openDialog).toHaveBeenCalledWith("locations", expect.anything());
    expect(choose.startSandbox).not.toHaveBeenCalled();
  });
});

describe("FavouritesPopup", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  it("lists New Sandbox…, the favourites and Edit Favourites…", async () => {
    const root = document.createElement("div");
    document.body.append(root);
    const favourite = favouriteOf("Review", "project", defaultConfig(), false);
    const client = fakeClient({ favourites: () => Promise.resolve({ project: [favourite], global: [] }) });
    const close = vi.fn();
    render(<FavouritesPopup client={client} close={close} />, root);
    await vi.waitFor(() => expect(root.textContent).toContain("Review"));
    expect(root.textContent).toContain("This project");
    expect(root.textContent).toContain("Edit Favourites…");
    [...root.querySelectorAll("button")].find((b) => b.textContent === "New Sandbox…")!.click();
    await vi.waitFor(() => expect(close).toHaveBeenCalled());
    expect(client.openDialog).toHaveBeenCalledWith("new-sandbox", { origin: "tw1" });
    render(null, root);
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
    const remove = () => [...root.querySelectorAll<HTMLButtonElement>("button")].filter((b) => b.textContent === "Remove");
    act(() => remove()[0].click());
    calls.length = 0;
    act(() => remove().at(-1)!.click());
    await settle();
    expect(calls.indexOf("offer")).toBeLessThan(calls.indexOf("editEntries"));
    expect(calls).toContain("modify list");
    expect(root.textContent).toContain("not running");
    expect(client.savePageState).toHaveBeenCalledWith("network/r8tq2c", ["b.example.com:80,443"]);
  });
});
