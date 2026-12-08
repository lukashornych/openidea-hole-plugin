import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, type TerminalView } from "./App";
import { type Pty, SessionManager, type StartServices, type Terminals } from "./session/manager";
import { MetadataPoller } from "./session/poller";
import { defaultConfig } from "./protocol";

const terminals: Terminals & TerminalView = {
  write() {},
  reset() {},
  dispose() {},
  size: () => ({ cols: 80, rows: 24 }),
  attach() {},
  focus() {},
};

const pty: Pty = { spawn: () => true, input() {}, resize() {}, kill() {} };

describe("App", () => {
  let root: HTMLElement;
  let manager: SessionManager;

  beforeEach(() => {
    root = document.createElement("div");
    document.body.append(root);
    const services: StartServices = {
      prepare: () =>
        Promise.resolve({
          program: "hole",
          args: [],
          env: {},
          instanceId: "r8tq2c",
          projectDirectory: "/home/user/demo",
        }),
      notify() {},
    };
    manager = new SessionManager(services, pty, new MetadataPoller(() => Promise.resolve([])), terminals);
  });

  afterEach(() => {
    render(null, root);
    document.body.innerHTML = "";
  });

  it("shows the empty state and starts a sandbox from it", () => {
    const start = vi.fn();
    render(<App manager={manager} terminals={terminals} onNewSandbox={start} />, root);
    expect(root.textContent).toContain("No sandboxes are running");
    root.querySelector<HTMLButtonElement>("button.link")!.click();
    expect(start).toHaveBeenCalledWith("agent");
  });

  it("says why Hole cannot start and disables starting", () => {
    render(
      <App
        manager={manager}
        terminals={terminals}
        capability={{ status: "unsupported", message: "This plugin needs Hole 2.6.0 or newer. Run `hole update`.", version: "2.5.0" }}
        onNewSandbox={() => {}}
      />,
      root,
    );
    expect(root.textContent).toContain("This plugin needs Hole 2.6.0 or newer.");
    expect(root.querySelector<HTMLButtonElement>("button.link")!.disabled).toBe(true);
  });

  it("shows a tab with its title, tooltip and header", async () => {
    await manager.start(defaultConfig(), "debug");
    render(<App manager={manager} terminals={terminals} onNewSandbox={() => {}} />, root);
    const tab = root.querySelector<HTMLElement>(".tab")!;
    expect(tab.textContent).toContain("claude · demo");
    expect(tab.title).toBe("Instance: r8tq2c\nProject: /home/user/demo");
    expect(tab.querySelector(".bug")).not.toBeNull();
    expect(root.querySelector(".header .project")!.textContent).toBe("demo");
    expect(root.querySelector<HTMLButtonElement>(".toolbar button")!.disabled).toBe(true);
  });
});
