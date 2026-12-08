import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Channel, type IdeBridge, RequestTimeout } from "../host/channel";
import { INPUT_CHUNK, INPUT_TICK_MS, PtyClient, clampColumns, clampRows } from "./ptyClient";

class FakeBridge implements IdeBridge {
  sent: Record<string, unknown>[] = [];
  private listener?: (text: string) => void;
  postMessage(text: string): void {
    this.sent.push(JSON.parse(text));
  }
  onMessage(listener: (text: string) => void): void {
    this.listener = listener;
  }
  receive(message: unknown): void {
    this.listener?.(typeof message === "string" ? message : JSON.stringify(message));
  }
}

describe("Channel", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("correlates replies by id and drops late ones", async () => {
    const bridge = new FakeBridge();
    const channel = new Channel(bridge);
    const probe = channel.request({ type: "probe" });
    const list = channel.request({ type: "list" });
    const t = channel.token;
    expect(t).toMatch(/^[0-9a-f]{12}$/);
    expect(bridge.sent.map((m) => [m.id, m.type, m.hole, m.kind])).toEqual([
      [`${t}-1`, "probe", 1, "request"],
      [`${t}-2`, "list", 1, "request"],
    ]);
    // a reply for another IDE window's page is not this page's
    bridge.receive({ hole: 1, kind: "reply", id: "other-2", ok: true, instances: [] });
    bridge.receive({ hole: 1, kind: "reply", id: `${t}-2`, ok: true, instances: [] });
    await expect(list).resolves.toMatchObject({ ok: true, instances: [] });

    vi.advanceTimersByTime(15_000);
    await expect(probe).rejects.toBeInstanceOf(RequestTimeout);
    bridge.receive({ hole: 1, kind: "reply", id: `${t}-1`, ok: true });
    bridge.receive("not json");
  });
});

describe("PtyClient", () => {
  let bridge: FakeBridge;
  let pty: PtyClient;
  let events: string[];

  beforeEach(() => {
    vi.useFakeTimers();
    bridge = new FakeBridge();
    pty = new PtyClient(new Channel(bridge));
    events = [];
  });
  afterEach(() => vi.useRealTimers());

  function spawn(sessionId = "t1-1"): boolean {
    return pty.spawn(
      sessionId,
      { program: "hole", args: ["start"], env: { TERM: "xterm-256color" }, cols: 1000, rows: 0 },
      {
        data: (data) => events.push(`data:${data}`),
        exit: (code) => events.push(`exit:${code}`),
        error: (message) => events.push(`error:${message}`),
      },
    );
  }

  it("spawns within the host's limits and acknowledges every chunk on receipt", () => {
    expect(spawn()).toBe(true);
    expect(bridge.sent[0]).toEqual({
      op: "pty-spawn",
      sessionId: "t1-1",
      program: "hole",
      args: ["start"],
      env: { TERM: "xterm-256color" },
      cols: 500,
      rows: 1,
    });
    bridge.receive({ op: "pty-data", sessionId: "t1-1", data: "hi", sequence: 7 });
    expect(bridge.sent[1]).toEqual({ op: "pty-ack", sessionId: "t1-1", sequence: 7 });
    expect(events).toEqual(["data:hi"]);
  });

  it("refuses requests the host would refuse", () => {
    expect(spawn("bad id")).toBe(false);
    expect(
      pty.spawn("ok", { program: "hole", args: Array(257).fill("x"), env: {}, cols: 80, rows: 24 }, {
        data() {},
        exit() {},
        error() {},
      }),
    ).toBe(false);
    expect(bridge.sent).toEqual([]);
    expect(clampColumns(1)).toBe(2);
    expect(clampRows(600)).toBe(500);
  });

  it("reports an exit once and forgets the session", () => {
    spawn();
    bridge.receive({ op: "pty-exit", sessionId: "t1-1", exitCode: null });
    bridge.receive({ op: "pty-data", sessionId: "t1-1", data: "late", sequence: 1 });
    expect(events).toEqual(["exit:null"]);
    expect(pty.isAlive("t1-1")).toBe(false);
  });

  it("ends the session on a host error and ignores other sessions", () => {
    spawn();
    bridge.receive({ op: "pty-data", sessionId: "other", data: "x", sequence: 1 });
    bridge.receive({ op: "pty-error", sessionId: "t1-1", error: "Too many PTY sessions" });
    expect(events).toEqual(["error:Too many PTY sessions"]);
    expect(bridge.sent.at(-1)).toEqual({ op: "pty-kill", sessionId: "t1-1" });
  });

  it("never splits a surrogate pair between chunks", () => {
    spawn();
    pty.input("t1-1", `${"a".repeat(INPUT_CHUNK - 1)}😀b`);
    const first = bridge.sent.find((m) => m.op === "pty-input")!.data as string;
    expect(first).toHaveLength(INPUT_CHUNK - 1);
    vi.advanceTimersByTime(INPUT_TICK_MS);
    expect(bridge.sent.filter((m) => m.op === "pty-input").at(-1)!.data).toBe("😀b");
  });

  it("sends large input in paced chunks and stops with a kill", () => {
    spawn();
    pty.input("t1-1", "a".repeat(INPUT_CHUNK * 2 + 10));
    const inputs = () => bridge.sent.filter((m) => m.op === "pty-input").map((m) => (m.data as string).length);
    expect(inputs()).toEqual([INPUT_CHUNK]);
    vi.advanceTimersByTime(INPUT_TICK_MS);
    expect(inputs()).toEqual([INPUT_CHUNK, INPUT_CHUNK]);
    pty.kill("t1-1");
    vi.advanceTimersByTime(INPUT_TICK_MS * 4);
    expect(inputs()).toEqual([INPUT_CHUNK, INPUT_CHUNK]);
    pty.resize("t1-1", 80, 24);
    expect(bridge.sent.at(-1)).toEqual({ op: "pty-kill", sessionId: "t1-1" });
  });
});
