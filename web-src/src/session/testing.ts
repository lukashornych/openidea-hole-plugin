/** Test doubles of the page's seams; used by the vitest suites only. */
import { type InstanceInfo, type InstanceStatus, defaultConfig } from "../protocol";
import type { TabView } from "./manager";
import * as Staged from "./staged";

export function instance(instanceId: string, status: InstanceStatus, extra: Partial<InstanceInfo> = {}): InstanceInfo {
  return {
    instanceId,
    instanceName: `demo-${instanceId}`,
    status,
    agent: "claude",
    profile: "",
    projectPath: "/home/user/demo",
    projectName: "demo",
    startedAt: "2026-10-21T10:14:03+02:00",
    uptimeSeconds: 5,
    docker: false,
    networks: [],
    settings: [],
    settingsFiles: [],
    flags: { debug: false, rebuild: false, unrestricted: false, dumpNetworkAccess: false, withDocker: false },
    pid: 4242,
    version: "2.8.0",
    runtimeEntryCount: 0,
    ...extra,
  };
}

/** A promise with its resolve and reject at hand. */
export function deferred<T>(): { promise: Promise<T>; resolve(value: T): void; reject(error: Error): void } {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

/** A tab as the UI sees it: a running agent in `/home/user/demo` unless `extra` says otherwise. */
export function tabView(id: string, instanceId: string, extra: Partial<TabView> = {}): TabView {
  return {
    id,
    config: defaultConfig(),
    mode: "agent",
    state: "running",
    instanceId,
    agentTitle: "",
    projectDirectory: "/home/user/demo",
    staged: Staged.NONE,
    checkout: "none",
    ...extra,
  };
}
