import { render } from "preact";
import "@xterm/xterm/css/xterm.css";
import { App } from "./App";
import type { Favourites } from "./favourites/model";
import { startFavourite } from "./favourites/start";
import type { IdeBridge } from "./host/channel";
import { createRuntime } from "./host/runtime";
import { FAVOURITES_REQUEST, FAVOURITES_REQUEST_TTL_MS, type HoleCapability, agentSpec } from "./protocol";
import { SessionManager, type TabView } from "./session/manager";
import { NoteDelivery } from "./session/noteDelivery";
import type { PluginClient } from "./host/client";
import { tabTitle } from "./session/presentation";
import { pasteName, pngBase64, typedPath } from "./terminal/imagePaste";
import { XtermTerminals } from "./terminal/xtermTerminals";
import { PageTrackingUi, SessionPrompts } from "./ui/SessionPrompts";
import "./ui/kit.css";
import "./main.css";

const ide = window.openidea;
// outside the IDE (a browser during development) nothing answers
const bridge: IdeBridge = ide ?? { postMessage() {}, onMessage() {} };

let manager: ReturnType<typeof createRuntime>["manager"] | undefined;
let pluginClient: PluginClient | undefined;
const tabOf = (tabId: string) => manager?.views().find((tab) => tab.id === tabId);
const titleOf = (tabId: string) => {
  const tab = tabOf(tabId);
  return tab ? tabTitle(tab.config, tab.agentTitle, SessionManager.folderOf(tab)) : "Hole";
};
/** Sandboxes already told why image paste is off: once per instance. */
const pasteOffTold = new Set<string>();
let pastes = 0;

const terminals = new XtermTerminals({
  input: (tabId, data) => manager?.input(tabId, data),
  resize: (tabId, cols, rows) => manager?.resize(tabId, cols, rows),
  title: (tabId, title) => manager?.setAgentTitle(tabId, title),
  copy: (tabId, text) => pluginClient?.copyFromSandbox(text, titleOf(tabId)),
  copyTooLarge: (tabId) => pluginClient?.copyTooLarge(titleOf(tabId)),
  pasteImage: (tabId, image) => void pasteImage(tabId, image),
  projectDirectory: (tabId) => {
    const tab = tabOf(tabId);
    return tab?.info?.projectPath ?? tab?.projectDirectory ?? undefined;
  },
  pathStates: (paths) => pluginClient?.pathStates(paths) ?? Promise.resolve(paths.map(() => null)),
  openPath: (path, line, column) => void pluginClient?.openFile(path, line, column),
  openUrl: (url) => void pluginClient?.openUrl(url),
  find: (tabId) => {
    findRequest = { tabId };
    draw();
  },
});

/** Saves a pasted image into the sandbox's paste folder and types its path in the sandbox. */
async function pasteImage(tabId: string, image: File): Promise<void> {
  const tab = tabOf(tabId);
  if (!tab || !pluginClient) return;
  if (!tab.pasteFolder) {
    const reason = tab.config.imagePaste ? (tab.pasteOff ?? "the sandbox has ended") : "image paste is off for this sandbox";
    if (!pasteOffTold.has(tab.instanceId)) {
      pasteOffTold.add(tab.instanceId);
      pluginClient.notify("warning", "Image not pasted", `Images cannot be pasted into this sandbox: ${reason}.`);
    }
    return;
  }
  if (image.size > 10 * 1000 * 1000 && image.type === "image/png") {
    pluginClient.notify("warning", "Image not pasted", "The image is larger than 10 MB.");
    return;
  }
  try {
    const data = await pngBase64(image);
    const saved = await pluginClient.pasteImage(tab.instanceId, pasteName(new Date(), ++pastes), data);
    // the tab may have restarted meanwhile: the path is of the program the image was pasted into
    const now = tabOf(tabId);
    if (saved.path && (now?.instanceId !== tab.instanceId || !now.pasteFolder)) {
      pluginClient.notify("warning", "Image not pasted", "The sandbox ended before the image was pasted.");
    } else if (saved.path) manager?.input(tabId, typedPath(saved.path, terminals.bracketedPaste(tabId)));
    else pluginClient.notify("warning", "Image not pasted", saved.error ?? "The image could not be saved.");
  } catch (e) {
    pluginClient.notify("warning", "Image not pasted", `The image could not be read: ${String(e)}`);
  }
}
const trackingUi = new PageTrackingUi();
const runtime = createRuntime(bridge, terminals, trackingUi);
const { client } = runtime;
const prompts = document.createElement("div");
document.body.append(prompts);
render(
  <SessionPrompts
    ui={trackingUi}
    olderHole={{ dismiss: () => client.dismissOlderHole(), recheck: () => client.recheckHole() }}
  />,
  prompts,
);
pluginClient = client;
/** This tool window's token: dialogs it opens start their sandboxes here (see `startSandbox`). */
const origin = runtime.channel.token;
manager = runtime.manager;
ide?.onThemeChange?.(() => terminals.retheme());

/** *Hole: Send Selection to Sandbox…* and *Send to Hole…*: the dialog opens from here, and the note arrives here. */
const notes = new NoteDelivery({
  origin,
  views: () => runtime.manager.views(),
  selected: () => runtime.manager.selected(),
  select: (tabId) => runtime.manager.select(tabId),
  input: (tabId, data) => runtime.manager.input(tabId, data),
  bracketedPaste: (tabId) => terminals.bracketedPaste(tabId),
  openDialog: (dialog, state) => client.openDialog(dialog, state),
  projectRoot: () => client.projectRoot(),
  notify: (level, title, body) => client.notify(level, title, body),
});

let capability: HoleCapability | undefined;
let favourites: Favourites = { project: [], global: [] };
/** A new object per offer, so the same instance offered again is a change. */
let restartOffer: { instanceId: string } | undefined;
/** A new object per *Hole: Start Favourite…*, so the same request again is a change. */
let favouritesRequest: object | undefined;
/** A new object per ⌘F, so the same tab again is a change. */
let findRequest: { tabId: string } | undefined;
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
      onEditFavourites={() => void client.openDialog("edit-favourites", { origin })}
      onFavourite={(favourite, mode) => startFavourite(client, favourite, mode, origin)}
      locations={client}
      favouritesRequest={favouritesRequest}
      findRequest={findRequest}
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
    restartOffer = { instanceId: event.instanceId };
    draw();
  } else if (event.type === "showFavourites" && (!event.origin || event.origin === origin)) {
    showFavourites();
  } else if (event.type === "noteRequested") {
    void notes.onNoteRequested(event.projectRoot, event.origin, event.references);
  } else if (event.type === "sendNote") {
    void notes.deliver(event.origin, event.instanceId, event.references, event.note);
  }
});

/** *Hole: Start Favourite…* asked for the favourites popup; the request it left is done. */
function showFavourites(): void {
  favouritesRequest = {};
  client.savePageState(FAVOURITES_REQUEST, null).catch(() => {});
  draw();
}

/**
 * A page loaded by the command itself (the tool window was never shown) missed its event: the request the command
 * left, if recent, opens the popup.
 */
async function pendingFavourites(): Promise<void> {
  const request = await client.pageState(FAVOURITES_REQUEST).catch(() => null);
  const at = typeof request === "object" && request !== null ? (request as { at?: unknown }).at : undefined;
  if (typeof at === "number" && Date.now() - at < FAVOURITES_REQUEST_TTL_MS) showFavourites();
}
/** Dialogs opened by a command (they know no tool window) start in the tool window used last. */
function rememberActive(): void {
  client.savePageState("active-window", origin).catch(() => {});
}

// favourites saved in another IDE window reach this one when it is shown again
// a request of *Hole: Start Favourite…* whose event went to a tool window that no longer takes it
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") {
    void loadFavourites();
    rememberActive();
    void pendingFavourites();
  }
});
window.addEventListener("focus", () => {
  void loadFavourites();
  rememberActive();
  void pendingFavourites();
});

draw();
// the first call to the code activates it before any terminal exists (an activation resets every PTY)
void probe().then(() => {
  rememberActive();
  // folders of sandboxes that ended while no page watched them (page reloaded, IDE killed)
  client.sweepFolders();
  void pendingFavourites();
  return loadFavourites();
});
