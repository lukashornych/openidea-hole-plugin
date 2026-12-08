import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { type InstanceInfo, type ListReply, type ProbeReply, parseReply, request } from "./protocol";

/** The fixtures shared with `crates/hole-plugin/src/protocol.rs`. */
function fixture(name: string): unknown {
  return JSON.parse(readFileSync(path.resolve(import.meta.dirname, "../../tests/protocol", name), "utf8"));
}

describe("protocol", () => {
  it("builds the requests of the fixtures", () => {
    expect(request("1", { type: "probe" })).toEqual(fixture("probe-request.json"));
    expect(request("2", { type: "list" })).toEqual(fixture("list-request.json"));
  });

  it("reads the probe reply", () => {
    const reply = parseReply(fixture("probe-reply.json"));
    expect(reply?.ok).toBe(true);
    const capability = (reply as unknown as ProbeReply).capability;
    expect(capability).toEqual({ status: "supported", message: "", version: "2.8.0" });
  });

  it("reads the list reply with every instance field", () => {
    const reply = parseReply(fixture("list-reply.json"));
    expect(reply?.ok).toBe(true);
    const instance: InstanceInfo = (reply as unknown as ListReply).instances[0];
    const expected: InstanceInfo = {
      instanceId: "r8tq2c",
      instanceName: "demo-r8tq2c",
      status: "running",
      agent: "claude",
      profile: "research",
      projectPath: "/home/user/demo",
      projectName: "demo",
      startedAt: "2026-10-21T10:14:03+02:00",
      uptimeSeconds: 754,
      docker: false,
      networks: ["hole-demo-r8tq2c_sandbox"],
      settings: ["global(~/.hole/settings.json)", "project"],
      settingsFiles: ["/home/user/.hole/settings.json"],
      flags: { debug: true, rebuild: false, unrestricted: false, dumpNetworkAccess: false, withDocker: false },
      pid: 48211,
      version: "2.8.0",
      runtimeEntryCount: 2,
    };
    expect(instance).toEqual(expected);
  });

  it("reads an error reply", () => {
    expect(parseReply(fixture("error-reply.json"))).toEqual({
      hole: 1,
      kind: "reply",
      id: "2",
      ok: false,
      error: "`hole list --json` failed",
    });
  });

  it("ignores what is not a plugin reply", () => {
    expect(parseReply({ op: "pty-data", data: "x" })).toBeNull();
    expect(parseReply({ hole: 2, kind: "reply", id: "1", ok: true })).toBeNull();
    expect(parseReply({ hole: 1, kind: "request", id: "1", type: "probe" })).toBeNull();
    expect(parseReply({ hole: 1, kind: "reply", id: "1", ok: false })).toBeNull();
    expect(parseReply("text")).toBeNull();
  });
});
