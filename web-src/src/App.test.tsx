import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, type AppProps, type AppServices, type TerminalView } from "./App";
import type { Favourite } from "./favourites/model";
import { defaultConfig } from "./protocol";
import { type Pty, SessionManager, type StartServices, type Terminals } from "./session/manager";
import { MetadataPoller } from "./session/poller";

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

function button(root: HTMLElement, text: string): HTMLButtonElement {
  return [...root.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.includes(text))!;
}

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
      onFavourites: vi.fn(),
      onEditFavourites: vi.fn(),
      onFavourite: vi.fn(),
    };
  });

  afterEach(() => {
    render(null, root);
    document.body.innerHTML = "";
  });

  it("shows the empty state with New Sandbox… and Edit Favourites…", () => {
    render(<App {...props} />, root);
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
    const tab = root.querySelector<HTMLElement>(".tab")!;
    expect(tab.textContent).toContain("claude · demo");
    expect(tab.title).toBe("Instance: r8tq2c\nProject: /home/user/demo");
    expect(tab.querySelector(".bug")).not.toBeNull();
    // until Hole reports the instance
    expect(root.querySelector(".header .skeleton")).not.toBeNull();
    expect(button(root, "Restart").disabled).toBe(true);
    root.querySelector<HTMLButtonElement>(".tab-action")!.click();
    expect(props.onFavourites).toHaveBeenCalled();
  });
});
