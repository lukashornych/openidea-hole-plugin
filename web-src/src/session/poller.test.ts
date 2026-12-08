import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { InstanceInfo } from "../protocol";
import { FAST_INTERVAL_MS, MetadataPoller, SLOW_INTERVAL_MS } from "./poller";
import { deferred, instance } from "./testing";

describe("MetadataPoller", () => {
  let listed: InstanceInfo[];
  let calls: number;
  let list: () => Promise<InstanceInfo[]>;

  beforeEach(() => {
    vi.useFakeTimers();
    listed = [];
    calls = 0;
    list = () => {
      calls++;
      return Promise.resolve(listed);
    };
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("follows an instance from not registered to running and slows down", async () => {
    const poller = new MetadataPoller(() => list());
    const seen: (InstanceInfo | undefined)[] = [];
    poller.subscribe("aaaaaa", (info) => seen.push(info));
    await vi.advanceTimersByTimeAsync(0);
    expect(seen).toEqual([undefined]);
    expect(poller.currentInterval()).toBe(FAST_INTERVAL_MS);

    listed = [instance("aaaaaa", "starting")];
    await vi.advanceTimersByTimeAsync(FAST_INTERVAL_MS);
    expect(seen.at(-1)?.status).toBe("starting");
    expect(poller.currentInterval()).toBe(FAST_INTERVAL_MS);

    listed = [instance("aaaaaa", "running")];
    await vi.advanceTimersByTimeAsync(FAST_INTERVAL_MS);
    expect(seen.at(-1)?.status).toBe("running");
    expect(poller.currentInterval()).toBe(SLOW_INTERVAL_MS);
    const before = calls;
    await vi.advanceTimersByTimeAsync(SLOW_INTERVAL_MS - 1);
    expect(calls).toBe(before);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls).toBe(before + 1);
  });

  it("makes one list call per round for all instances and fans out by ID", async () => {
    const poller = new MetadataPoller(() => list());
    listed = [instance("aaaaaa", "running"), instance("bbbbbb", "starting")];
    const a: (string | undefined)[] = [];
    const b: (string | undefined)[] = [];
    poller.subscribe("aaaaaa", (info) => a.push(info?.status));
    poller.subscribe("bbbbbb", (info) => b.push(info?.status));
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toBe(1);
    expect(a).toEqual(["running"]);
    expect(b).toEqual(["starting"]);
  });

  it("delivers nothing for a failed poll and keeps polling", async () => {
    let fail = true;
    const poller = new MetadataPoller(() => (fail ? Promise.reject(new Error("no engine")) : list()));
    const seen: (InstanceInfo | undefined)[] = [];
    poller.subscribe("aaaaaa", (info) => seen.push(info));
    await vi.advanceTimersByTimeAsync(0);
    expect(seen).toEqual([]);
    fail = false;
    await vi.advanceTimersByTimeAsync(FAST_INTERVAL_MS);
    expect(seen).toEqual([undefined]);
  });

  it("never overlaps polls and stops with the last subscription", async () => {
    const answers: ReturnType<typeof deferred<InstanceInfo[]>>[] = [];
    const poller = new MetadataPoller(() => {
      calls++;
      const answer = deferred<InstanceInfo[]>();
      answers.push(answer);
      return answer.promise;
    });
    const stop = poller.subscribe("aaaaaa", () => {});
    await vi.advanceTimersByTimeAsync(0);
    poller.subscribe("bbbbbb", () => {});
    poller.refreshNow();
    await vi.advanceTimersByTimeAsync(5 * FAST_INTERVAL_MS);
    expect(calls).toBe(1);
    answers[0].resolve([]);
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toBe(2);
    answers[1].resolve([]);
    stop();
    expect(poller.isActive()).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    const unsubscribeAll = poller.subscribe("cccccc", () => {});
    unsubscribeAll();
    expect(poller.isActive()).toBe(true);
  });

  it("is idle without subscribers and a throwing listener does not break the others", async () => {
    const poller = new MetadataPoller(() => list());
    const stop = poller.subscribe("aaaaaa", () => {
      throw new Error("boom");
    });
    const seen: unknown[] = [];
    poller.subscribe("aaaaaa", (info) => seen.push(info));
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    await vi.advanceTimersByTimeAsync(0);
    expect(seen).toHaveLength(1);
    expect(error).toHaveBeenCalled();
    stop();
    error.mockRestore();

    let idleCalls = 0;
    const idle = new MetadataPoller(() => {
      idleCalls++;
      return Promise.resolve([]);
    });
    const off = idle.subscribe("aaaaaa", () => {});
    off();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(idleCalls).toBe(0);
    expect(idle.isActive()).toBe(false);
  });
});
