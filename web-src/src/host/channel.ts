/**
 * The page's one channel to the IDE: `openidea.postMessage` / `onMessage`. It carries the plugin's own
 * requests to the code (correlated by id, with a timeout) and the host's PTY protocol (`op: "pty-…"`).
 */
import { type Reply, type Request, parseReply, request } from "../protocol";

/** What the IDE injects into the frame as `window.openidea` (the part the page uses). */
export interface IdeBridge {
  postMessage(text: string): void;
  onMessage(listener: (text: string) => void): unknown;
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
} as const satisfies Record<Request["type"], number>;

/** A request that ended without a reply of the code. */
export class RequestTimeout extends Error {}

interface Pending {
  resolve(reply: Reply<Record<string, unknown>>): void;
  reject(error: Error): void;
  timer: ReturnType<typeof setTimeout>;
}

export class Channel {
  private nextId = 1;
  private readonly pending = new Map<string, Pending>();
  private readonly ptyListeners: ((message: PtyMessage) => void)[] = [];

  constructor(private readonly bridge: IdeBridge) {
    bridge.onMessage((text) => this.receive(text));
  }

  /** Sends a request and resolves with the code's reply (`ok` true or false); rejects on a timeout. */
  request<T>(body: Request): Promise<Reply<T>> {
    const id = String(this.nextId++);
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
