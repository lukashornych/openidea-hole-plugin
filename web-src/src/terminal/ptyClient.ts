/**
 * The page side of the IDE's web-frame PTY bridge (`pty-spawn`, `pty-input`, `pty-resize`, `pty-kill`,
 * `pty-ack`; the host answers `pty-data`, `pty-exit`, `pty-error`). Facts it relies on are in
 * `documentation/developer/platform.md` (PTY bridge):
 *
 * - every `pty-data` chunk is acknowledged on receipt, or the host sends no further chunk;
 * - a killed session reports nothing more, and an error text is localised (never branch on it);
 * - the host refuses a request outside its limits, so the client never sends one: the session id pattern,
 *   2–500 columns, 1–500 rows, 256 arguments of 4 Ki characters;
 * - more than 64 Ki characters of unwritten input end the session, so input is sent in paced chunks. There
 *   is no ack to pace against: a large paste into a program that does not read (e.g. during an image build)
 *   can still end it.
 */
import type { Channel, PtyMessage } from "../host/channel";

export interface PtyHandlers {
  data(data: string): void;
  /** The program ended by itself; `code` is null when the host does not know it. */
  exit(code: number | null): void;
  /** The host ended the session (or never started it); the text is for the user. */
  error(message: string): void;
}

export interface SpawnRequest {
  program: string;
  args: string[];
  env: Record<string, string>;
  cols: number;
  rows: number;
}

const SESSION_ID = /^[\w.-]{1,64}$/;
/** Input sent per tick; with the tick it bounds the input rate well below what a PTY takes. */
export const INPUT_CHUNK = 4 * 1024;
export const INPUT_TICK_MS = 100;

export function clampColumns(cols: number): number {
  return Math.min(500, Math.max(2, Math.floor(cols) || 2));
}

export function clampRows(rows: number): number {
  return Math.min(500, Math.max(1, Math.floor(rows) || 1));
}

interface Session {
  handlers: PtyHandlers;
  input: string;
  timer?: ReturnType<typeof setTimeout>;
}

export class PtyClient {
  private readonly sessions = new Map<string, Session>();

  constructor(private readonly channel: Channel) {
    channel.onPty((message) => this.receive(message));
  }

  /** Starts a program in a new session; `sessionId` must be new. Returns false for an invalid request. */
  spawn(sessionId: string, request: SpawnRequest, handlers: PtyHandlers): boolean {
    if (
      !SESSION_ID.test(sessionId) ||
      this.sessions.has(sessionId) ||
      request.args.length > 256 ||
      request.args.some((arg) => arg.length > 4096 || arg.includes("\0"))
    ) {
      return false;
    }
    this.sessions.set(sessionId, { handlers, input: "" });
    this.channel.sendPty({
      op: "pty-spawn",
      sessionId,
      program: request.program,
      args: request.args,
      env: request.env,
      cols: clampColumns(request.cols),
      rows: clampRows(request.rows),
    });
    return true;
  }

  input(sessionId: string, data: string): void {
    const session = this.sessions.get(sessionId);
    if (!session || !data) return;
    session.input += data;
    this.flushInput(sessionId, session);
  }

  resize(sessionId: string, cols: number, rows: number): void {
    if (!this.sessions.has(sessionId)) return;
    this.channel.sendPty({ op: "pty-resize", sessionId, cols: clampColumns(cols), rows: clampRows(rows) });
  }

  /** Ends the session; the host sends nothing more for it. */
  kill(sessionId: string): void {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    this.forget(sessionId, session);
    this.channel.sendPty({ op: "pty-kill", sessionId });
  }

  isAlive(sessionId: string): boolean {
    return this.sessions.has(sessionId);
  }

  private flushInput(sessionId: string, session: Session): void {
    if (session.timer !== undefined || !session.input) return;
    let cut = Math.min(INPUT_CHUNK, session.input.length);
    // never split a surrogate pair: a lone half is not valid text
    const last = session.input.charCodeAt(cut - 1);
    if (cut < session.input.length && last >= 0xd800 && last <= 0xdbff) cut--;
    const chunk = session.input.slice(0, cut);
    session.input = session.input.slice(chunk.length);
    this.channel.sendPty({ op: "pty-input", sessionId, data: chunk });
    if (session.input) {
      session.timer = setTimeout(() => {
        session.timer = undefined;
        if (this.sessions.get(sessionId) === session) this.flushInput(sessionId, session);
      }, INPUT_TICK_MS);
    }
  }

  private forget(sessionId: string, session: Session): void {
    clearTimeout(session.timer);
    this.sessions.delete(sessionId);
  }

  private receive(message: PtyMessage): void {
    const session = this.sessions.get(message.sessionId);
    if (!session) return;
    switch (message.op) {
      case "pty-data":
        // acknowledged on receipt: the host hands over the next chunk only after the ack
        this.channel.sendPty({ op: "pty-ack", sessionId: message.sessionId, sequence: message.sequence });
        if (typeof message.data === "string") session.handlers.data(message.data);
        break;
      case "pty-exit":
        this.forget(message.sessionId, session);
        session.handlers.exit(typeof message.exitCode === "number" ? message.exitCode : null);
        break;
      case "pty-error":
        // some errors leave the session running: end it, so it never outlives what the page shows
        this.kill(message.sessionId);
        session.handlers.error(typeof message.error === "string" ? message.error : "PTY error");
        break;
    }
  }
}
