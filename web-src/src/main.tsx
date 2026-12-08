import { render } from "preact";
import "@xterm/xterm/css/xterm.css";
import { App } from "./App";
import type { IdeBridge } from "./host/channel";
import { createRuntime } from "./host/runtime";
import type { HoleCapability, StartMode } from "./protocol";
import { defaultConfig } from "./protocol";
import { XtermTerminals } from "./terminal/xtermTerminals";
import "./main.css";

declare global {
  interface Window {
    openidea?: IdeBridge & { onThemeChange?(listener: () => void): unknown };
  }
}

const ide = window.openidea;
// outside the IDE (a browser during development) nothing answers
const bridge: IdeBridge = ide ?? { postMessage() {}, onMessage() {} };

let manager: ReturnType<typeof createRuntime>["manager"] | undefined;
const terminals = new XtermTerminals({
  input: (tabId, data) => manager?.input(tabId, data),
  resize: (tabId, cols, rows) => manager?.resize(tabId, cols, rows),
  title: (tabId, title) => manager?.setAgentTitle(tabId, title),
});
const runtime = createRuntime(bridge, terminals);
manager = runtime.manager;
ide?.onThemeChange?.(() => terminals.retheme());

let capability: HoleCapability | undefined;
const root = document.getElementById("app")!;

function draw(): void {
  render(<App manager={runtime.manager} terminals={terminals} capability={capability} onNewSandbox={start} />, root);
}

async function probe(): Promise<void> {
  capability = await runtime.probe();
  draw();
}

/**
 * Until the New Sandbox dialog exists, a new sandbox starts the defaults: the agent `claude` in the project
 * root.
 */
function start(mode: StartMode): void {
  void runtime.manager.start(defaultConfig(), mode).then(() => {
    // a refused start may mean Hole changed (removed, updated): the empty state follows it
    if (!runtime.manager.views().length) void probe();
  });
}

draw();
// the first call to the code activates it before any terminal exists (an activation resets every PTY)
void probe();
