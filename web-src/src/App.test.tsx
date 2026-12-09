import { render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, type AppProps, type AppServices, type TerminalView } from "./App";
import type { Favourite } from "./favourites/model";
import { defaultConfig } from "./protocol";
import { type Pty, SessionManager, type StartServices, type Terminals } from "./session/manager";
import { MetadataPoller } from "./session/poller";
import { instance } from "./session/testing";

const terminals: Terminals & TerminalView = {
  write() {},
  reset() {},
  dispose() {},
  size: () => ({ cols: 80, rows: 24 }),
  attach() {},
  focus() {},
};

const pty: Pty = { spawn: () => true, input() {}, resize() {}, kill() {} };

const services: AppServices = {
  settingsFile: () => Promise.resolve(undefined),
  createSettingsFile: () => Promise.resolve(undefined),
  openFile: () => Promise.resolve(),
  copy: () => Promise.resolve(false),
};

/** A button by its text, or an icon button by its label. */
function button(root: HTMLElement, text: string): HTMLButtonElement {
  return [...root.querySelectorAll<HTMLButtonElement>("button")].find(
    (b) => b.textContent?.includes(text) || b.getAttribute("aria-label") === text,
  )!;
}

/** A row of the open list popup by its label. */
function popupRow(text: string): HTMLElement | undefined {
  return [...document.querySelectorAll<HTMLElement>(".k-popup .k-row")].find(
    (row) => row.querySelector(".k-row-label")?.textContent === text,
  );
}

const locations = {
  worktrees: () => Promise.resolve({ projectRoot: "/home/user/demo", worktrees: [] }),
  recentFolders: () => Promise.resolve(["/home/user/scratch"]),
  saveRecentFolders: vi.fn(() => Promise.resolve()),
  isDirectory: () => Promise.resolve(true),
  startSandbox: vi.fn(() => Promise.resolve(true)),
  startInPickedFolder: vi.fn(() => Promise.resolve(undefined)),
  notify: vi.fn(),
};

const review: Favourite = { name: "Review", scope: "global", config: { ...defaultConfig(), agent: "codex" }, projectPath: "" };

describe("App", () => {
  let root: HTMLElement;
  let manager: SessionManager;
  let props: AppProps;

  beforeEach(() => {
    root = document.createElement("div");
    document.body.append(root);
    const startServices: StartServices = {
      prepare: () =>
        Promise.resolve({
          program: "hole",
          args: [],
          env: {},
          shellEnv: {},
          instanceId: "r8tq2c",
          projectDirectory: "/home/user/demo",
          pasteFolder: null,
          pasteOff: null,
          tracking: null,
          trackingOff: null,
        }),
      notify() {},
    };
    manager = new SessionManager(startServices, pty, new MetadataPoller(() => Promise.resolve([])), terminals);
    props = {
      manager,
      terminals,
      services,
      favourites: { project: [], global: [] },
      onNewSandbox: vi.fn(),
      onEditFavourites: vi.fn(),
      onFavourite: vi.fn(() => Promise.resolve(true)),
      locations,
    };
  });

  afterEach(() => {
    render(null, root);
    document.body.innerHTML = "";
  });

  it("shows the empty state with New Sandbox… and Edit Favourites…", () => {
    render(<App {...props} />, root);
    expect(root.querySelector("h1")?.textContent).toBe("Hole");
    expect(root.textContent).toContain("No sandboxes are running");
    button(root, "New Sandbox…").click();
    expect(props.onNewSandbox).toHaveBeenCalled();
    button(root, "Edit Favourites…").click();
    expect(props.onEditFavourites).toHaveBeenCalled();
  });

  it("starts a favourite of the empty state, in Debug Shell with Shift", () => {
    render(<App {...props} favourites={{ project: [], global: [review] }} />, root);
    expect(root.textContent).toContain("Shift+click starts in Debug Shell");
    expect(root.textContent).toContain("All projects");
    button(root, "Review").dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }));
    expect(props.onFavourite).toHaveBeenCalledWith(review, "debug");
  });

  it("says why Hole cannot start and shows the favourites as text", () => {
    render(
      <App
        {...props}
        favourites={{ project: [], global: [review] }}
        capability={{ status: "unsupported", message: "This plugin needs Hole 2.6.0 or newer. Run `hole update`.", version: "2.5.0" }}
      />,
      root,
    );
    expect(root.textContent).toContain("This plugin needs Hole 2.6.0 or newer.");
    expect(button(root, "Review")).toBeUndefined();
  });

  it("shows a tab with its title, tooltip and header, and + opens the favourites", async () => {
    await manager.start(defaultConfig(), "debug");
    render(<App {...props} />, root);
    expect(root.querySelector(".tabs .tool-title")?.textContent).toBe("Hole");
    const tab = root.querySelector<HTMLElement>(".tab")!;
    expect(tab.textContent).toContain("claude · demo");
    expect(tab.title).toBe("Instance: r8tq2c\nProject: /home/user/demo");
    expect(tab.querySelector(".bug")).not.toBeNull();
    // until Hole reports the instance
    expect(root.querySelector(".header .skeleton")).not.toBeNull();
    expect(button(root, "Restart").disabled).toBe(true);
    act(() => root.querySelector<HTMLButtonElement>(".tab-action")!.click());
    expect(popupRow("New Sandbox…")).toBeDefined();
    expect(popupRow("Edit Favourites…")).toBeDefined();
    // typing goes to the filter, not to the agent
    expect(document.activeElement).toBe(document.querySelector(".k-popup input"));
    // `+` again closes it
    act(() => root.querySelector<HTMLButtonElement>(".tab-action")!.click());
    expect(document.querySelector(".k-popup")).toBeNull();
  });

  it("chooses a favourite in the popup with the keyboard, in Debug Shell with Shift+Enter", async () => {
    await manager.start(defaultConfig(), "agent");
    render(<App {...props} favourites={{ project: [], global: [review] }} />, root);
    act(() => root.querySelector<HTMLButtonElement>(".tab-action")!.click());
    const popup = document.querySelector<HTMLElement>(".k-popup")!;
    expect(popup.textContent).toContain("All projects");
    expect(popup.textContent).toContain("Shift+click starts in Debug Shell");
    // New Sandbox… is first, the favourite second
    act(() => {
      popup.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    });
    act(() => {
      popup.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", shiftKey: true, bubbles: true }));
    });
    expect(props.onFavourite).toHaveBeenCalledWith(review, "debug");
    await act(() => new Promise((r) => setTimeout(r)));
    expect(document.querySelector(".k-popup")).toBeNull();
  });

  it("filters the favourites and closes on Escape", async () => {
    await manager.start(defaultConfig(), "agent");
    render(<App {...props} favourites={{ project: [], global: [review, { ...review, name: "Docs" }] }} />, root);
    act(() => root.querySelector<HTMLButtonElement>(".tab-action")!.click());
    const filter = document.querySelector<HTMLInputElement>(".k-popup input")!;
    act(() => {
      filter.value = "doc";
      filter.dispatchEvent(new Event("input", { bubbles: true }));
    });
    expect(popupRow("Docs")).toBeDefined();
    expect(popupRow("Review")).toBeUndefined();
    expect(popupRow("New Sandbox…")).toBeUndefined();
    act(() => {
      filter.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    });
    expect(document.querySelector(".k-popup")).toBeNull();
  });

  it("asks where a favourite without a path starts, in the location popup", async () => {
    const choose = { favourite: review, mode: "agent" as const, origin: "tw1" };
    props.onFavourite = vi.fn(() => Promise.resolve(choose));
    render(<App {...props} favourites={{ project: [], global: [review] }} />, root);
    act(() => button(root, "Review").click());
    await act(() => new Promise((r) => setTimeout(r)));
    const popup = document.querySelector<HTMLElement>(".k-popup")!;
    expect(popup.textContent).toContain("Start 'Review' in");
    await vi.waitFor(() => expect(popupRow("Project root")).toBeDefined());
    expect(popupRow("scratch")?.textContent).toContain("/home/user/scratch");
    act(() => popupRow("Project root")!.click());
    await act(() => new Promise((r) => setTimeout(r)));
    expect(locations.startSandbox).toHaveBeenCalledWith({ ...review.config, projectPath: "." }, "agent", "tw1");
    expect(document.querySelector(".k-popup")).toBeNull();
  });

  it("opens the favourites popup for Hole: Start Favourite… and More…", async () => {
    const many = Array.from({ length: 7 }, (_, i) => ({ ...review, name: `Fav ${i}` }));
    const { rerender } = { rerender: (request?: object) => render(<App {...props} favourites={{ project: [], global: many }} favouritesRequest={request} />, root) };
    act(() => rerender());
    expect(document.querySelector(".k-popup")).toBeNull();
    act(() => rerender({}));
    expect(popupRow("Fav 6")).toBeDefined();
    act(() => {
      document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    });
    expect(document.querySelector(".k-popup")).toBeNull();
    act(() => button(root, "More…").click());
    expect(popupRow("Fav 6")).toBeDefined();
  });

  it("asks about the restart at every offer, also twice for one instance", async () => {
    const list = vi.fn(() => Promise.resolve([instance("r8tq2c", "running")]));
    manager = new SessionManager(
      (manager as unknown as { services: StartServices }).services,
      pty,
      new MetadataPoller(list, 10, 10),
      terminals,
    );
    await manager.start(defaultConfig(), "agent");
    await new Promise((r) => setTimeout(r, 30));
    expect(manager.views()[0].state).toBe("running");
    const shown = vi.fn();
    const offer = () =>
      act(() => {
        render(<App {...props} manager={manager} restartOffer={{ instanceId: "r8tq2c" }} onRestartOfferShown={shown} />, root);
      });
    offer();
    expect(root.textContent).toContain("Restart 'claude' in 'demo'");
    act(() => button(root, "Cancel").click());
    expect(root.textContent).not.toContain("Restart 'claude' in 'demo'");
    offer();
    expect(root.textContent).toContain("Restart 'claude' in 'demo'");
    expect(shown).toHaveBeenCalledTimes(2);
  });

  it("splits a pane from the tab's context menu, each pane showing its own tab with its own +", async () => {
    const attached: string[] = [];
    let n = 0;
    const services = (manager as unknown as { services: StartServices }).services;
    const prepare = services.prepare;
    services.prepare = async (...args) => ({ ...(await prepare(...args))!, instanceId: `r8tq2${++n}` });
    await manager.start(defaultConfig(), "agent");
    await manager.start(defaultConfig(), "agent");
    const focused: string[] = [];
    const view = { ...terminals, attach: (id: string) => void attached.push(id), focus: (id: string) => void focused.push(id) };
    act(() => {
      render(<App {...props} terminals={view} />, root);
    });
    expect(root.querySelectorAll(".pane")).toHaveLength(1);
    const second = root.querySelectorAll<HTMLElement>(".tab")[1];
    act(() => {
      second.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 10, clientY: 10 }));
    });
    attached.length = 0;
    focused.length = 0;
    act(() => {
      button(root, "Split Right").dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    });
    const panes = root.querySelectorAll(".pane");
    expect(panes).toHaveLength(2);
    expect(root.querySelector(".split.row")).not.toBeNull();
    expect([...panes].map((p) => p.querySelectorAll(".tab").length)).toEqual([1, 1]);
    expect(root.querySelectorAll(".tab-action")).toHaveLength(2);
    // the tool window's name only in the first pane
    expect([...panes].map((p) => p.querySelector(".tool-title") !== null)).toEqual([true, false]);
    // the new pane elements get their terminals back, and the selected one the focus
    expect(new Set(attached)).toEqual(new Set(manager.views().map((t) => t.id)));
    expect(focused).toEqual([manager.selected()]);
    // Escape closes the menu and goes no further
    act(() => {
      root.querySelectorAll<HTMLElement>(".tab")[0].dispatchEvent(new MouseEvent("contextmenu", { bubbles: true }));
    });
    const escape = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
    const reached = vi.fn();
    root.addEventListener("keydown", reached);
    act(() => {
      root.querySelector(".tab")!.dispatchEvent(escape);
    });
    expect(root.querySelector(".tab-menu")).toBeNull();
    expect(reached).not.toHaveBeenCalled();
    // closing the right one's tab drops its pane
    act(() => manager.close(manager.views()[1].id));
    expect(root.querySelectorAll(".pane")).toHaveLength(1);
  });

  it("drags a tab with the pointer onto another tab's place and to the edge of a pane", async () => {
    let n = 0;
    const services = (manager as unknown as { services: StartServices }).services;
    const prepare = services.prepare;
    services.prepare = async (...args) => ({ ...(await prepare(...args))!, instanceId: `r8tq2${++n}` });
    await manager.start(defaultConfig(), "agent");
    await manager.start(defaultConfig(), "agent");
    act(() => {
      render(<App {...props} />, root);
    });
    const titles = () => [...root.querySelectorAll(".pane")].map((p) => p.querySelectorAll(".tab").length);
    const [first, second] = manager.views().map((t) => t.id);
    const tabElements = () => root.querySelectorAll<HTMLElement>(".tab");
    let under: Element = tabElements()[0];
    document.elementFromPoint = () => under;
    const drag = (from: HTMLElement, x: number, y: number) => {
      act(() => {
        from.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, button: 0, clientX: 100, clientY: 5 }));
      });
      act(() => {
        document.dispatchEvent(new MouseEvent("pointermove", { bubbles: true, clientX: x, clientY: y }));
      });
      act(() => {
        document.dispatchEvent(new MouseEvent("pointerup", { bubbles: true, clientX: x, clientY: y }));
      });
    };
    // a press without movement is no drag
    act(() => {
      tabElements()[1].dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, button: 0, clientX: 100, clientY: 5 }));
      document.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
    });
    expect([...tabElements()].map((t) => t.textContent)).toHaveLength(2);
    drag(tabElements()[1], 10, 5);
    expect(manager.selected()).toBe(second);
    // the second tab took the first one's place
    expect(root.querySelector(".tab.selected")?.parentElement?.querySelector(".tab")).toBe(root.querySelector(".tab.selected"));
    // onto the right edge of the pane's body: a split
    const body = root.querySelector<HTMLElement>(".pane-body")!;
    body.getBoundingClientRect = () => ({ left: 0, top: 30, width: 400, height: 200 }) as DOMRect;
    under = body;
    drag(tabElements()[0], 390, 100);
    expect(titles()).toEqual([1, 1]);
    expect(root.querySelector(".split.row")).not.toBeNull();
    expect(manager.views().map((t) => t.id)).toEqual([first, second]);
  });
});
