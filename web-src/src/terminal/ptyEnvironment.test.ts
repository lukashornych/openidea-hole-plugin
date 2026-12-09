import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Pty } from "../session/manager";
import type { PtyHandlers, SpawnRequest } from "./ptyClient";
import { LIST_TIMEOUT_MS, listPtyEnvironment, namesOf } from "./ptyEnvironment";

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
