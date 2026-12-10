/**
 * The page's one channel to the IDE: `openidea.postMessage` / `onMessage`. It carries the plugin's own
 * requests to the code (correlated by id, with a timeout) and the host's PTY protocol (`op: "pty-…"`).
 */
import { type PluginEvent, type Reply, type Request, parseEvent, parseReply, request } from "../protocol";

/** What the IDE injects into the frame as `window.openidea` (the part the page uses). */
export interface IdeBridge {
  postMessage(text: string): void;
  onMessage(listener: (text: string) => void): unknown;
}

/** `window.openidea` as the IDE injects it into the plugin's pages (the part the pages use). */
export interface OpenIdea extends IdeBridge {
  onThemeChange?(listener: () => void): unknown;
  /** Only in a dialog's page. */
  dialog?: { close(): Promise<unknown> };
}

declare global {
  interface Window {
    openidea?: OpenIdea;
  }
}

/** A host message of the PTY protocol (`op` starts with `pty-`). */
export type PtyMessage = Record<string, unknown> & { op: string; sessionId: string };

/** How long a request may take before the page gives up on it; a late reply is dropped. */
export const REQUEST_TIMEOUT_MS = {
  probe: 15_000,
  list: 15_000,
  // the code runs `hole version` and `hole settings resolve` inside a 60 s task
  prepareStart: 70_000,
  notify: 10_000,
  checkout: 15_000,
  settingsFile: 15_000,
  // `hole settings create` and `get` inside a task
  createSettingsFile: 70_000,
  openFile: 15_000,
  openUrl: 10_000,
  copyFromSandbox: 10_000,
  copyTooLarge: 10_000,
  pasteImage: 30_000,
  // queued behind a session listing of up to 60 s; a late answer would lose the session a restart continues
  cleanupFolders: 70_000,
  // `hole version`, `settings resolve` and the agent's files inside a 60 s task
  sessionOffer: 70_000,
  setConsent: 10_000,
  dismissOlderHole: 10_000,
  recheckHole: 15_000,
  sweepFolders: 15_000,
  pathStates: 10_000,
  copy: 10_000,
  projectRoot: 10_000,
  // the IDE's folder chooser waits for the user
  startInPickedFolder: 3_600_000,
  worktrees: 15_000,
  formChecks: 15_000,
  preview: 10_000,
  // the IDE's folder chooser waits for the user
  pickDirectory: 3_600_000,
  isDirectory: 10_000,
  favourites: 10_000,
  saveFavourites: 10_000,
  recentFolders: 10_000,
  saveRecentFolders: 10_000,
  openDialog: 10_000,
  dialogState: 10_000,
  // queued behind the form checks of a dialog
  startSandbox: 30_000,
  // a gateway apply and `list-blocked` run inside a 60 s task
  modify: 70_000,
  networkFiles: 70_000,
  editEntries: 70_000,
  libraryFiles: 70_000,
  editLibrary: 70_000,
  offerRestartOnClose: 10_000,
  pageState: 10_000,
  savePageState: 10_000,
  sendNote: 10_000,
} as const satisfies Record<Request["type"], number>;

/** A request that ended without a reply of the code. */
export class RequestTimeout extends Error {}

interface Pending {
  resolve(reply: Reply<Record<string, unknown>>): void;
  reject(error: Error): void;
  timer: ReturnType<typeof setTimeout>;
}

/** A random token for this page: request ids carry it, so a reply meant for a page in another IDE window
 * (the code's messages reach every window's page of a view) is never taken for one of this page's. */
function randomToken(): string {
  const bytes = new Uint8Array(6);
  crypto.getRandomValues(bytes);
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

export class Channel {
  /** This page's token (see {@link randomToken}). */
  readonly token = randomToken();
  private nextId = 1;
  private readonly pending = new Map<string, Pending>();
  private readonly ptyListeners: ((message: PtyMessage) => void)[] = [];
  private readonly eventListeners: ((event: PluginEvent) => void)[] = [];

  constructor(private readonly bridge: IdeBridge) {
    bridge.onMessage((text) => this.receive(text));
  }

  /** Sends a request and resolves with the code's reply (`ok` true or false); rejects on a timeout. */
  request<T>(body: Request): Promise<Reply<T>> {
    const id = `${this.token}-${this.nextId++}`;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new RequestTimeout(`The plugin did not answer '${body.type}' in time`));
      }, REQUEST_TIMEOUT_MS[body.type]);
      this.pending.set(id, { resolve: resolve as Pending["resolve"], reject, timer });
      this.bridge.postMessage(JSON.stringify(request(id, body)));
    });
  }

  /** Sends a message of the host's PTY protocol. */
  sendPty(message: PtyMessage): void {
    this.bridge.postMessage(JSON.stringify(message));
  }

  onPty(listener: (message: PtyMessage) => void): void {
    this.ptyListeners.push(listener);
  }

  /** Listens to the events the code sends (e.g. a dialog asking the tool window to start a sandbox). */
  onEvent(listener: (event: PluginEvent) => void): void {
    this.eventListeners.push(listener);
  }

  private receive(text: string): void {
    let value: unknown;
    try {
      value = JSON.parse(text);
    } catch {
      return;
    }
    const reply = parseReply(value);
    if (reply) {
      const pending = this.pending.get(reply.id);
      if (pending) {
        this.pending.delete(reply.id);
        clearTimeout(pending.timer);
        pending.resolve(reply);
      }
      return;
    }
    const event = parseEvent(value);
    if (event) {
      for (const listener of this.eventListeners) listener(event);
      return;
    }
    const message = value as Record<string, unknown>;
    if (
      typeof message === "object" &&
      message !== null &&
      typeof message.op === "string" &&
      message.op.startsWith("pty-") &&
      typeof message.sessionId === "string"
    ) {
      for (const listener of this.ptyListeners) listener(message as PtyMessage);
    }
  }
}
