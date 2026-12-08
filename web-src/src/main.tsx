import { render } from "preact";
import "@xterm/xterm/css/xterm.css";
import { App } from "./App";
import type { Favourites } from "./favourites/model";
import { startFavourite } from "./favourites/start";
import type { IdeBridge } from "./host/channel";
import { createRuntime } from "./host/runtime";
import { type HoleCapability, agentSpec } from "./protocol";
import { SessionManager, type TabView } from "./session/manager";
import { XtermTerminals } from "./terminal/xtermTerminals";
import "./main.css";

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
const { client } = runtime;
/** This tool window's token: dialogs it opens start their sandboxes here (see `startSandbox`). */
const origin = runtime.channel.token;
manager = runtime.manager;
ide?.onThemeChange?.(() => terminals.retheme());

let capability: HoleCapability | undefined;
let favourites: Favourites = { project: [], global: [] };
let restartOffer: string | undefined;
const root = document.getElementById("app")!;

function draw(): void {
  render(
    <App
      manager={runtime.manager}
      terminals={terminals}
      services={client}
      capability={capability}
      favourites={favourites}
      onNewSandbox={() => void client.openDialog("new-sandbox", { origin })}
      onFavourites={() => void client.openDialog("favourites", { origin })}
      onEditFavourites={() => void client.openDialog("edit-favourites", { origin })}
      onFavourite={(favourite, mode) => void startFavourite(client, favourite, mode, origin).catch((e) => console.error(e))}
      onNetwork={(tab) => void client.openDialog("network", sandboxState(tab))}
      onLibraries={(tab) =>
        void client.openDialog("libraries", {
          ...sandboxState(tab),
          startLibraries: tab.config.libraries,
          running: tab.state === "running",
        })
      }
      restartOffer={restartOffer}
      onRestartOfferShown={() => {
        restartOffer = undefined;
      }}
    />,
    root,
  );
}

/** What the Network and Libraries dialogs open with. */
function sandboxState(tab: TabView) {
  return {
    instanceId: tab.instanceId,
    projectDirectory: tab.info?.projectPath ?? tab.projectDirectory ?? "",
    agentSpec: agentSpec(tab.config),
    folder: SessionManager.folderOf(tab),
    unrestricted: tab.info?.flags.unrestricted ?? tab.config.unrestrictedNetwork,
  };
}

async function probe(): Promise<void> {
  capability = await runtime.probe();
  draw();
}

async function loadFavourites(): Promise<void> {
  try {
    favourites = await client.favourites();
    draw();
  } catch (e) {
    console.error(e);
  }
}

runtime.channel.onEvent((event) => {
  // the code's events reach the Hole tool window of every IDE window: a start belongs to the one that asked
  if (event.type === "startSandbox" && (!event.origin || event.origin === origin)) {
    void runtime.manager.start(event.config, event.mode).then(() => {
      // a refused start may mean Hole changed (removed, updated): the empty state follows it
      if (!runtime.manager.views().length) void probe();
    });
  } else if (event.type === "favouritesChanged") {
    void loadFavourites();
  } else if (event.type === "offerRestart") {
    restartOffer = event.instanceId;
    draw();
  }
});
/** Dialogs opened by a command (they know no tool window) start in the tool window used last. */
function rememberActive(): void {
  client.savePageState("active-window", origin).catch(() => {});
}

// favourites saved in another IDE window reach this one when it is shown again
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") {
    void loadFavourites();
    rememberActive();
  }
});
window.addEventListener("focus", () => {
  void loadFavourites();
  rememberActive();
});

draw();
// the first call to the code activates it before any terminal exists (an activation resets every PTY)
void probe().then(() => {
  rememberActive();
  return loadFavourites();
});
