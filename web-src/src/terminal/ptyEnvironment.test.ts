import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Pty } from "../session/manager";
import type { PtyHandlers, SpawnRequest } from "./ptyClient";
import { acceptedEnvironment, LIST_TIMEOUT_MS, listPtyEnvironment, namesOf, PROBE_TIMEOUT_MS } from "./ptyEnvironment";

class FakePty implements Pty {
  spawned: { id: string; request: SpawnRequest; handlers: PtyHandlers }[] = [];
  killed: string[] = [];
  refuse = false;
  spawn(id: string, request: SpawnRequest, handlers: PtyHandlers): boolean {
    if (this.refuse) return false;
    this.spawned.push({ id, request, handlers });
    return true;
  }
  input(): void {}
  resize(): void {}
  kill(id: string): void {
    this.killed.push(id);
  }
}

describe("namesOf", () => {
  it("takes the names of a PTY's printenv, line continuations of a value included", () => {
    expect(namesOf("PATH=/usr/bin\r\nHOME=/home/user\r\n second line\r\nA_1=x=y\r\n")).toEqual(["A_1", "HOME", "PATH"]);
    expect(namesOf("")).toEqual([]);
  });
});

describe("listPtyEnvironment", () => {
  let pty: FakePty;

  beforeEach(() => {
    vi.useFakeTimers();
    pty = new FakePty();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("runs printenv without added variables and answers with the names only", async () => {
    const names = listPtyEnvironment(pty);
    const [{ request, handlers }] = pty.spawned;
    expect(request).toMatchObject({ program: "printenv", args: [], env: {} });
    handlers.data("PATH=/usr/bin\r\nTOKEN=");
    handlers.data("secret\r\n");
    handlers.exit(0);
    expect(await names).toEqual(["PATH", "TOKEN"]);
  });

  it("answers null when printenv cannot run, fails or does not finish", async () => {
    pty.refuse = true;
    expect(await listPtyEnvironment(pty)).toBeNull();
    pty.refuse = false;

    const refusals: string[] = [];
    const refused = listPtyEnvironment(pty, (message) => refusals.push(message));
    pty.spawned.at(-1)!.handlers.error("process:printenv capability not granted");
    expect(await refused).toBeNull();
    expect(refusals).toEqual(["process:printenv capability not granted"]);

    const failed = listPtyEnvironment(pty);
    pty.spawned.at(-1)!.handlers.exit(1);
    expect(await failed).toBeNull();

    const hung = listPtyEnvironment(pty, (message) => refusals.push(message));
    await vi.advanceTimersByTimeAsync(LIST_TIMEOUT_MS);
    expect(await hung).toBeNull();
    expect(pty.killed).toEqual([pty.spawned.at(-1)!.id]);
    // only a host error is a refusal, not a timeout
    expect(refusals).toHaveLength(1);
  });
});

/** The IDE's check of a PTY's added variables: a name its own environment has refuses the whole spawn. */
class HostRulePty extends FakePty {
  constructor(private readonly ideEnvironment: Set<string>) {
    super();
  }
  override spawn(id: string, request: SpawnRequest, handlers: PtyHandlers): boolean {
    super.spawn(id, request, handlers);
    const refused = Object.keys(request.env).some((name) => this.ideEnvironment.has(name));
    queueMicrotask(() =>
      refused ? handlers.error("PTY environment may only add variables, within the size limits") : handlers.exit(0),
    );
    return true;
  }
}

describe("acceptedEnvironment", () => {
  /**
   * Regression: the printenv listing of an IDE launched from a shell with mise lacked its `__MISE*` names (the
   * listing's alphabetical tail), the code added them, and the IDE refused every start's login-shell variables.
   */
  it("keeps the variables the IDE accepts and finds each refused name", async () => {
    const pty = new HostRulePty(new Set(["__MISE_DIFF", "__MISE_SESSION", "PATH"]));
    const env = {
      API_URL: "https://example.com",
      HOLE_RUNTIME: "podman",
      PROJECT_PATH: "/home/user/project",
      __MISE_DIFF: "x",
      __MISE_SESSION: "y",
      lower_case: "z",
    };
    const checked = await acceptedEnvironment(pty, env);
    expect(checked.env).toEqual({
      API_URL: "https://example.com",
      HOLE_RUNTIME: "podman",
      PROJECT_PATH: "/home/user/project",
      lower_case: "z",
    });
    expect(checked.refused.sort()).toEqual(["__MISE_DIFF", "__MISE_SESSION"]);
    expect(pty.spawned.every(({ request }) => request.program === "printenv")).toBe(true);
  });

  it("probes once when the IDE accepts all, and not at all without variables", async () => {
    const pty = new HostRulePty(new Set(["PATH"]));
    const env = { PROJECT_PATH: "/home/user/project", API_URL: "https://example.com" };
    expect(await acceptedEnvironment(pty, env)).toEqual({ env, refused: [] });
    expect(pty.spawned).toHaveLength(1);
    expect(await acceptedEnvironment(pty, {})).toEqual({ env: {}, refused: [] });
    expect(pty.spawned).toHaveLength(1);
  });

  it("leaves the variables as they are when the IDE does not answer", async () => {
    vi.useFakeTimers();
    try {
      const pty = new FakePty();
      const env = { PROJECT_PATH: "/home/user/project" };
      const checked = acceptedEnvironment(pty, env);
      await vi.advanceTimersByTimeAsync(PROBE_TIMEOUT_MS);
      expect(await checked).toEqual({ env, refused: [] });
      expect(pty.killed).toEqual([pty.spawned[0].id]);
    } finally {
      vi.useRealTimers();
    }
  });
});
