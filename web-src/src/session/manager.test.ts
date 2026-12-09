import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  type InstanceInfo,
  type PrepareStartReply,
  type SandboxConfig,
  type StartMode,
  type TrackingRequest,
  defaultConfig,
} from "../protocol";
import type { PtyHandlers, SpawnRequest } from "../terminal/ptyClient";
import {
  GONE_GRACE_MS,
  KILL_SETTLE_MS,
  MAX_SANDBOXES,
  type Pty,
  SessionManager,
  type StartServices,
  type Terminals,
  reportsInstanceIdConflict,
} from "./manager";
import { FAST_INTERVAL_MS, MetadataPoller } from "./poller";
import { deferred, instance } from "./testing";

class FakePty implements Pty {
  sessions = new Map<string, { request: SpawnRequest; handlers: PtyHandlers }>();
  killed: string[] = [];
  inputs: [string, string][] = [];
  refuse = false;

  spawn(sessionId: string, request: SpawnRequest, handlers: PtyHandlers): boolean {
    if (this.refuse) return false;
    this.sessions.set(sessionId, { request, handlers });
    return true;
  }
  input(sessionId: string, data: string): void {
    this.inputs.push([sessionId, data]);
  }
  resize(): void {}
  kill(sessionId: string): void {
    this.killed.push(sessionId);
    this.sessions.delete(sessionId);
  }
  /** The newest live session. */
  last(): { id: string; request: SpawnRequest; handlers: PtyHandlers } {
    const [id, session] = [...this.sessions].at(-1)!;
    return { id, ...session };
  }
  exit(sessionId: string, code: number | null): void {
    const session = this.sessions.get(sessionId)!;
    this.sessions.delete(sessionId);
    session.handlers.exit(code);
  }
}

class FakeTerminals implements Terminals {
  written = new Map<string, string>();
  resets: string[] = [];
  disposed: string[] = [];
  write(tabId: string, data: string): void {
    this.written.set(tabId, (this.written.get(tabId) ?? "") + data);
  }
  reset(tabId: string): void {
    this.resets.push(tabId);
    this.written.set(tabId, "");
  }
  dispose(tabId: string): void {
    this.disposed.push(tabId);
  }
  size(): { cols: number; rows: number } {
    return { cols: 120, rows: 30 };
  }
}

let ids = 0;

function prepared(instanceId = `id${String(++ids).padStart(4, "0")}`): PrepareStartReply {
  return {
    program: "hole",
    args: ["start", "claude", ".", "--instance-id", instanceId],
    env: { TERM: "xterm-256color" },
    shellEnv: {},
    instanceId,
    projectDirectory: "/home/user/demo",
    pasteFolder: null,
    pasteOff: null,
    tracking: null,
    trackingOff: null,
  };
}

describe("SessionManager", () => {
  let pty: FakePty;
  let terminals: FakeTerminals;
  let listed: InstanceInfo[];
  let notifications: string[];
  let refusals: number;
  let prepares: { config: SandboxConfig; mode: StartMode; restart: boolean }[];
  let answer: (restart: boolean) => Promise<PrepareStartReply | null>;
  let manager: SessionManager;

  beforeEach(() => {
    vi.useFakeTimers();
    pty = new FakePty();
    terminals = new FakeTerminals();
    listed = [];
    notifications = [];
    refusals = 0;
    prepares = [];
    answer = () => Promise.resolve(prepared());
    const services: StartServices = {
      prepare: (config, mode, restart) => {
        prepares.push({ config, mode, restart });
        return answer(restart);
      },
      notify: (_level, title, body) => notifications.push(`${title}: ${body}`),
      shellEnvRefused: () => {
        refusals++;
      },
    };
    // one interval, so a test advances one poll at a time
    const poller = new MetadataPoller(() => Promise.resolve(listed), FAST_INTERVAL_MS, FAST_INTERVAL_MS);
    manager = new SessionManager(services, pty, poller, terminals, () => Date.now());
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  async function started(mode: StartMode = "agent") {
    await manager.start(defaultConfig(), mode);
    await vi.advanceTimersByTimeAsync(0);
    const view = manager.views().at(-1)!;
    return { view, session: pty.last() };
  }

  async function poll(...infos: InstanceInfo[]) {
    listed = infos;
    await vi.advanceTimersByTimeAsync(FAST_INTERVAL_MS);
  }

  it("opens a selected tab running the prepared program and follows Hole's status", async () => {
    const { view, session } = await started();
    expect(session.request).toEqual({
      program: "hole",
      args: ["start", "claude", ".", "--instance-id", view.instanceId],
      env: { TERM: "xterm-256color" },
      cols: 120,
      rows: 30,
    });
    expect(manager.selected()).toBe(view.id);
    expect(view.state).toBe("starting");
    expect(SessionManager.folderOf(view)).toBe("demo");

    await poll(instance(view.instanceId, "running"));
    expect(manager.views()[0].state).toBe("running");
    await poll(instance(view.instanceId, "stopping"));
    expect(manager.views()[0].state).toBe("stopping");

    session.handlers.data("hello");
    expect(terminals.written.get(view.id)).toBe("hello");
    manager.input(view.id, "x");
    expect(pty.inputs).toEqual([[session.id, "x"]]);
  });

  it("adds the login-shell variables, and starts without them once when the IDE refuses them", async () => {
    answer = () => Promise.resolve({ ...prepared(), shellEnv: { PROJECT_PATH: "/home/user/project" } });
    const { view, session } = await started();
    expect(session.request.env).toEqual({ PROJECT_PATH: "/home/user/project", TERM: "xterm-256color" });

    session.handlers.error("PTY environment may only add variables");
    const retry = pty.last();
    expect(retry.id).not.toBe(session.id);
    expect(retry.request.env).toEqual({ TERM: "xterm-256color" });
    expect(retry.request.args).toEqual(session.request.args);
    expect(refusals).toBe(1);
    expect(manager.views()[0]).toMatchObject({ id: view.id, state: "starting", instanceId: view.instanceId });
    expect(notifications).toEqual([]);

    retry.handlers.data("Starting…");
    retry.handlers.data("…");
    expect(notifications).toEqual([
      "Hole sandbox started without your shell variables: The IDE refused to add the variables of your login shell (PTY environment may only add variables), so the sandbox does not see them. File › Reload Environment adds them to new sandboxes.",
    ]);
  });

  it("tells only the ordinary failure when the start without the variables fails too", async () => {
    answer = () => Promise.resolve({ ...prepared(), shellEnv: { PROJECT_PATH: "/home/user/project" } });
    const { session } = await started();
    session.handlers.error("process:hole is not approved");
    pty.last().handlers.error("process:hole is not approved");
    expect(manager.views()[0].state).toBe("exited");
    expect(notifications).toEqual(["Hole sandbox not started: The Hole process could not be started: process:hole is not approved"]);
  });

  it("does not start again without the variables once the program printed something", async () => {
    answer = () => Promise.resolve({ ...prepared(), shellEnv: { PROJECT_PATH: "/home/user/project" } });
    const { session } = await started();
    session.handlers.data("Starting…");
    session.handlers.error("PTY output limit exceeded");
    expect(pty.last().id).toBe(session.id);
    expect(manager.views()[0].state).toBe("exited");
  });

  it("opens no tab when the code refuses the start", async () => {
    answer = () => Promise.resolve(null);
    await manager.start(defaultConfig(), "agent");
    expect(manager.views()).toEqual([]);
    expect(pty.sessions.size).toBe(0);
  });

  it("closes the tab when the program ends with 0 and keeps it exited otherwise", async () => {
    const first = await started();
    pty.exit(first.session.id, 0);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()).toEqual([]);
    expect(terminals.disposed).toEqual([first.view.id]);

    const second = await started();
    pty.exit(second.session.id, 1);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()[0]).toMatchObject({ state: "exited", exitCode: 1 });
    manager.close(second.view.id);
    expect(manager.views()).toEqual([]);
  });

  it("ends a live program on close and selects the previously selected tab", async () => {
    const a = await started();
    const b = await started();
    const c = await started();
    manager.select(a.view.id);
    manager.select(c.view.id);
    manager.close(c.view.id);
    expect(pty.killed).toEqual([c.session.id]);
    expect(manager.selected()).toBe(a.view.id);
    manager.close(a.view.id);
    expect(manager.selected()).toBe(b.view.id);
  });

  it("retries once with a new instance ID when Hole refuses the ID", async () => {
    const { view, session } = await started();
    session.handlers.data(`\u001b[0;31m[ERROR] instance ID '${view.instanceId}' is already in use by /x\u001b[0m\r\n`);
    pty.exit(session.id, 1);
    await vi.advanceTimersByTimeAsync(0);
    const retried = manager.views()[0];
    expect(retried.state).toBe("starting");
    expect(retried.instanceId).not.toBe(view.instanceId);

    const again = pty.last();
    again.handlers.data(`[ERROR] instance ID '${retried.instanceId}' has leftovers of an abandoned sandbox\n`);
    pty.exit(again.id, 1);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()[0]).toMatchObject({ state: "exited", exitCode: 1 });
    expect(prepares).toHaveLength(2);
  });

  it("recognises Hole's refusals of an instance ID only", () => {
    expect(reportsInstanceIdConflict("[ERROR] instance ID 'r8tq2c' is already in use by /x", "r8tq2c")).toBe(true);
    expect(reportsInstanceIdConflict("[ERROR] instance ID 'aaaaaa' is already in use by /x", "r8tq2c")).toBe(false);
    expect(reportsInstanceIdConflict("[ERROR] invalid instance ID 'BAD'", "BAD")).toBe(false);
  });

  it("ends a tab whose instance left hole list without an exit, after a grace period", async () => {
    const { view, session } = await started();
    await poll();
    await vi.advanceTimersByTimeAsync(GONE_GRACE_MS * 2);
    // never seen: not gone
    expect(manager.views()[0].state).toBe("starting");

    await poll(instance(view.instanceId, "running"));
    await poll();
    await vi.advanceTimersByTimeAsync(GONE_GRACE_MS - 1);
    expect(manager.views()[0].state).toBe("running");
    await vi.advanceTimersByTimeAsync(1);
    expect(manager.views()[0]).toMatchObject({ state: "exited", exitCode: null });
    expect(pty.killed).toEqual([session.id]);
  });

  it("closes normally when the exit follows the instance leaving hole list", async () => {
    const { view, session } = await started();
    await poll(instance(view.instanceId, "stopping"));
    await poll();
    pty.exit(session.id, 0);
    await vi.advanceTimersByTimeAsync(GONE_GRACE_MS);
    expect(manager.views()).toEqual([]);
  });

  it("restarts a running tab only after the start is prepared, with a new ID in the same tab", async () => {
    const { view, session } = await started();
    await poll(instance(view.instanceId, "running"));
    const next = deferred<PrepareStartReply | null>();
    answer = () => next.promise;
    expect(manager.restart(view.id)).toBe(true);
    expect(manager.restart(view.id)).toBe(false);
    expect(manager.views()[0].restartingSince).toBeDefined();
    // the old sandbox runs while the start is prepared
    expect(pty.killed).toEqual([]);

    next.resolve(prepared("newid1"));
    await vi.advanceTimersByTimeAsync(0);
    expect(pty.killed).toEqual([session.id]);
    expect(manager.restart(view.id)).toBe(false);
    await vi.advanceTimersByTimeAsync(KILL_SETTLE_MS);
    // cleared only once the new program runs
    expect(terminals.resets).toEqual([view.id]);
    const restarted = manager.views()[0];
    expect(restarted).toMatchObject({ id: view.id, state: "starting", instanceId: "newid1", restartingSince: undefined });
    expect(prepares.at(-1)?.restart).toBe(true);
  });

  it("leaves a running sandbox alone when the restart is refused", async () => {
    const { view, session } = await started();
    await poll(instance(view.instanceId, "running"));
    answer = () => Promise.resolve(null);
    manager.restart(view.id);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()[0]).toMatchObject({ state: "running", restartingSince: undefined });
    expect(pty.killed).toEqual([]);
    expect(pty.sessions.has(session.id)).toBe(true);
  });

  it("refuses a restart while starting and relaunches an exited tab without ending anything", async () => {
    const { view, session } = await started();
    expect(manager.restart(view.id)).toBe(false);
    pty.exit(session.id, 2);
    await vi.advanceTimersByTimeAsync(0);
    answer = () => Promise.resolve(null);
    expect(manager.restart(view.id)).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    // the old exit code stays
    expect(manager.views()[0]).toMatchObject({ state: "exited", exitCode: 2 });
    answer = () => Promise.resolve(prepared("again1"));
    manager.restart(view.id);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()[0]).toMatchObject({ state: "starting", instanceId: "again1" });
  });

  it("goes on with a restart when the old program ends meanwhile, and closing wins", async () => {
    const { view, session } = await started();
    await poll(instance(view.instanceId, "running"));
    const next = deferred<PrepareStartReply | null>();
    answer = () => next.promise;
    manager.restart(view.id);
    pty.exit(session.id, 0);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()).toHaveLength(1);
    next.resolve(prepared("after1"));
    await vi.advanceTimersByTimeAsync(KILL_SETTLE_MS);
    expect(manager.views()[0]).toMatchObject({ state: "starting", instanceId: "after1" });

    const pending = deferred<PrepareStartReply | null>();
    answer = () => pending.promise;
    pty.exit(pty.last().id, 3);
    await vi.advanceTimersByTimeAsync(0);
    manager.restart(view.id);
    manager.close(view.id);
    pending.resolve(prepared("late01"));
    await vi.advanceTimersByTimeAsync(KILL_SETTLE_MS);
    expect(manager.views()).toEqual([]);
    // nothing is spawned for a closed tab
    expect([...pty.sessions.keys()]).toEqual([]);
  });

  it("ends the tab when a refused restart follows an exit during the preparation", async () => {
    const { view, session } = await started();
    await poll(instance(view.instanceId, "running"));
    const next = deferred<PrepareStartReply | null>();
    answer = () => next.promise;
    manager.restart(view.id);
    pty.exit(session.id, 4);
    next.resolve(null);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()[0]).toMatchObject({ state: "exited", exitCode: 4 });
  });

  it("starts at most eight sandboxes and reports a host error", async () => {
    for (let i = 0; i < MAX_SANDBOXES; i++) await started();
    await manager.start(defaultConfig(), "agent");
    expect(manager.views()).toHaveLength(MAX_SANDBOXES);
    expect(notifications).toEqual(["Hole sandbox not started: At most 8 sandboxes can run in one window."]);

    const last = pty.last();
    last.handlers.error("PTY output limit exceeded");
    expect(manager.views().at(-1)).toMatchObject({ state: "exited", exitCode: null });
    expect(notifications.at(-1)).toBe("Hole sandbox not started: The Hole process could not be started: PTY output limit exceeded");
  });

  it("drops output and exits of an earlier program of the tab", async () => {
    const { view, session } = await started();
    await poll(instance(view.instanceId, "running"));
    manager.restart(view.id);
    await vi.advanceTimersByTimeAsync(KILL_SETTLE_MS);
    session.handlers.data("stale");
    session.handlers.exit(1);
    await vi.advanceTimersByTimeAsync(0);
    expect(terminals.written.get(view.id)).toBe("");
    expect(manager.views()[0].state).toBe("starting");
  });

  it("refuses a restart while a refused instance ID is retried, so no second program starts", async () => {
    const { view, session } = await started();
    await poll(instance(view.instanceId, "running"));
    const retry = deferred<PrepareStartReply | null>();
    answer = () => retry.promise;
    session.handlers.data(`[ERROR] instance ID '${view.instanceId}' is already in use by /x\n`);
    pty.exit(session.id, 1);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.restart(view.id)).toBe(false);
    retry.resolve(prepared("retry1"));
    await vi.advanceTimersByTimeAsync(0);
    expect(pty.sessions.size).toBe(1);
    expect(manager.views()[0].instanceId).toBe("retry1");
  });

  it("closes the tab when a refused restart follows an exit with 0", async () => {
    const { view, session } = await started();
    await poll(instance(view.instanceId, "running"));
    const next = deferred<PrepareStartReply | null>();
    answer = () => next.promise;
    manager.restart(view.id);
    pty.exit(session.id, 0);
    next.resolve(null);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()).toEqual([]);
  });

  it("keeps the old exit code when a relaunch cannot be spawned", async () => {
    const { view, session } = await started();
    pty.exit(session.id, 5);
    await vi.advanceTimersByTimeAsync(0);
    pty.refuse = true;
    manager.restart(view.id);
    await vi.advanceTimersByTimeAsync(0);
    expect(manager.views()[0]).toMatchObject({ state: "exited", exitCode: 5 });
    expect(terminals.resets).toEqual([]);
  });

  it("does not relaunch an exited tab when eight sandboxes run", async () => {
    const first = await started();
    pty.exit(first.session.id, 1);
    await vi.advanceTimersByTimeAsync(0);
    for (let i = 0; i < MAX_SANDBOXES; i++) await started();
    expect(manager.restart(first.view.id)).toBe(false);
    expect(notifications.at(-1)).toBe("Hole sandbox not started: At most 8 sandboxes can run in one window.");
  });

  it("tells the UI while a start is prepared", async () => {
    const next = deferred<PrepareStartReply | null>();
    answer = () => next.promise;
    const start = manager.start(defaultConfig(), "agent");
    expect(manager.isStarting()).toBe(true);
    next.resolve(null);
    await start;
    expect(manager.isStarting()).toBe(false);
  });

  it("restarts with the staged pill changes and keeps them until a program started with them", async () => {
    const { view } = await started();
    manager.toggleDocker(view.id);
    // nothing to stage before Hole reported the instance
    expect(manager.views()[0].staged).toEqual({});
    await poll(instance(view.instanceId, "running", { docker: false }));
    manager.toggleDocker(view.id);
    manager.toggleUnrestricted(view.id);
    expect(manager.views()[0].staged).toEqual({ docker: true, unrestricted: true });

    answer = () => Promise.resolve(null);
    manager.restart(view.id);
    await vi.advanceTimersByTimeAsync(0);
    // a refused restart keeps the staging
    expect(manager.views()[0].staged).toEqual({ docker: true, unrestricted: true });
    expect(prepares.at(-1)?.config).toMatchObject({ withDocker: true, unrestrictedNetwork: true });

    answer = () => Promise.resolve(prepared());
    manager.restart(view.id);
    await vi.advanceTimersByTimeAsync(KILL_SETTLE_MS);
    expect(manager.views()[0].staged).toEqual({ docker: undefined, unrestricted: undefined });
    expect(manager.views()[0].config).toMatchObject({ withDocker: true, unrestrictedNetwork: true });
  });

  it("records the agent's terminal title", async () => {
    const { view } = await started("debug");
    manager.setAgentTitle(view.id, "✳ Fix");
    expect(manager.views()[0]).toMatchObject({ agentTitle: "✳ Fix", mode: "debug" });
  });
});

describe("SessionManager with session tracking", () => {
  const ID = "6f1c2d3e-4a5b-4c6d-8e7f-001122334455";
  let pty: FakePty;
  let requests: (TrackingRequest | undefined)[];
  let choice: TrackingRequest | null | undefined;
  let lastSession: string | null | undefined;
  let cleaned: [string, string | undefined][];
  let manager: SessionManager;
  let terminals: FakeTerminals;
  let listed: InstanceInfo[];

  function trackedReply(resumeId: string | null): PrepareStartReply {
    return { ...prepared(), tracking: { agent: "claude", resumeId, hooked: true } };
  }

  beforeEach(() => {
    vi.useFakeTimers();
    pty = new FakePty();
    terminals = new FakeTerminals();
    requests = [];
    cleaned = [];
    choice = { policy: "resume", sessionId: ID };
    lastSession = null;
    listed = [];
    const services: StartServices = {
      prepare: (_config, _mode, _restart, tracking) => {
        requests.push(tracking);
        if (tracking === undefined) return Promise.resolve(prepared());
        const resume = tracking.policy === "resume" ? tracking.sessionId : tracking.policy === "continue" ? (tracking.exitedSession ?? null) : null;
        return Promise.resolve(trackedReply(tracking.policy === "continue" && tracking.exitedResumeFailed ? null : resume));
      },
      chooseSession: () => Promise.resolve(choice),
      cleanup: (instanceId, agent) => {
        cleaned.push([instanceId, agent]);
        return Promise.resolve(lastSession);
      },
      notify: () => {},
    };
    const poller = new MetadataPoller(() => Promise.resolve(listed), FAST_INTERVAL_MS, FAST_INTERVAL_MS);
    manager = new SessionManager(services, pty, poller, terminals, () => Date.now());
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("starts nothing when the popup is cancelled", async () => {
    choice = null;
    await manager.start(defaultConfig(), "agent");
    expect(manager.views()).toEqual([]);
    expect(requests).toEqual([]);
  });

  it("continues the session the hook reported when an exited tab is relaunched", async () => {
    await manager.start(defaultConfig(), "agent");
    const tab = manager.views()[0];
    expect(tab.tracking?.resumeId).toBe(ID);
    lastSession = "7a1c2d3e-4a5b-4c6d-8e7f-001122334455";
    pty.exit(pty.last().id, 1);
    await vi.advanceTimersByTimeAsync(0);
    expect(cleaned).toEqual([[tab.instanceId, "claude"]]);
    expect(manager.views()[0].state).toBe("exited");
    expect(manager.restart(tab.id)).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(requests.at(-1)).toEqual({ policy: "continue", exitedSession: lastSession, exitedResumeFailed: false });
  });

  it("drops a resumed session that failed before its hook reported", async () => {
    await manager.start(defaultConfig(), "agent");
    const tab = manager.views()[0];
    pty.exit(pty.last().id, 1);
    await vi.advanceTimersByTimeAsync(0);
    manager.restart(tab.id);
    await vi.advanceTimersByTimeAsync(0);
    expect(requests.at(-1)).toEqual({ policy: "continue", exitedSession: ID, exitedResumeFailed: true });
  });

  it("keeps the session when the code could not tell whether the hook reported", async () => {
    lastSession = undefined;
    await manager.start(defaultConfig(), "agent");
    const tab = manager.views()[0];
    pty.exit(pty.last().id, 1);
    await vi.advanceTimersByTimeAsync(0);
    manager.restart(tab.id);
    await vi.advanceTimersByTimeAsync(0);
    expect(requests.at(-1)).toEqual({ policy: "continue", exitedSession: ID, exitedResumeFailed: false });
  });

  it("lets the code read the running attempt's session on a restart, and tells why tracking is off", async () => {
    await manager.start(defaultConfig(), "agent");
    const tab = manager.views()[0];
    listed = [instance(tab.instanceId, "running")];
    await vi.advanceTimersByTimeAsync(FAST_INTERVAL_MS);
    expect(manager.restart(tab.id)).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(requests.at(-1)).toEqual({
      policy: "continue",
      exitedSession: ID,
      exitedResumeFailed: false,
      runningInstance: tab.instanceId,
    });

    choice = { policy: "new" };
    const services = (manager as unknown as { services: StartServices }).services;
    services.prepare = () => Promise.resolve({ ...prepared(), trackingOff: "no files.include brings ~/.claude" });
    await manager.start(defaultConfig(), "agent");
    const second = manager.views().at(-1)!;
    expect(terminals.written.get(second.id)).toContain("Session tracking is off: no files.include brings ~/.claude.");
  });
});
