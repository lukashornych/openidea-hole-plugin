import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  parseEvent,
  type CheckoutReply,
  type InstanceInfo,
  type OpenFileReply,
  type SettingsFileReply,
  type ListReply,
  type PrepareStartReply,
  type ProbeReply,
  type SessionOfferReply,
  agentSpec,
  defaultConfig,
  parseReply,
  request,
} from "./protocol";

const SESSION = "6f1c2d3e-4a5b-4c6d-8e7f-001122334455";

/** The fixtures shared with `crates/hole-plugin/src/protocol.rs`. */
function fixture(name: string): unknown {
  return JSON.parse(readFileSync(path.resolve(import.meta.dirname, "../../tests/protocol", name), "utf8"));
}

describe("protocol", () => {
  it("builds the requests of the fixtures", () => {
    expect(request("1", { type: "probe" })).toEqual(fixture("probe-request.json"));
    expect(request("2", { type: "list" })).toEqual(fixture("list-request.json"));
  });

  it("builds the start and notify requests of the fixtures", () => {
    const config = {
      ...defaultConfig(),
      profile: "research",
      libraries: [{ path: "~/lib", readWrite: true }],
      agentArgs: "--model opus",
    };
    expect(agentSpec(config)).toBe("claude:research");
    const tracking = { policy: "continue", exitedSession: SESSION, exitedResumeFailed: false } as const;
    expect(request("3", { type: "prepareStart", config, mode: "agent", restart: false, tracking, inheritedEnv: ["HOME", "PATH"] })).toEqual(
      fixture("prepare-start-request.json"),
    );
    expect(
      request("4", {
        type: "notify",
        level: "warning",
        title: "Hole sandbox not started",
        body: "At most 8 sandboxes can run in one window.",
      }),
    ).toEqual(fixture("notify-request.json"));
  });

  it("reads the prepare-start reply", () => {
    const reply = parseReply(fixture("prepare-start-reply.json")) as unknown as PrepareStartReply;
    expect(reply.program).toBe("hole");
    expect(reply.env).toEqual({});
    expect(reply.shellEnv).toEqual({ PROJECT_PATH: "/home/user/demo" });
    expect(reply.instanceId).toBe("r8tq2c");
    expect(reply.args.at(-1)).toBe(SESSION);
    expect(reply.projectDirectory).toBe("/home/user/demo");
    expect(reply.tracking).toEqual({ agent: "claude", resumeId: SESSION, hooked: true });
  });

  it("builds and reads the session requests", () => {
    const config = {
      ...defaultConfig(),
      profile: "research",
      libraries: [{ path: "~/lib", readWrite: true }],
      agentArgs: "--model opus",
    };
    expect(request("7", { type: "sessionOffer", config, mode: "agent", open: [{ instanceId: "k3m9xz", resumeId: null }] })).toEqual(
      fixture("session-offer-request.json"),
    );
    const offer = parseReply(fixture("session-offer-reply.json")) as unknown as SessionOfferReply;
    expect(offer.state === "offer" && offer.sessions[0].id).toBe(SESSION);
    expect((parseReply(fixture("cleanup-reply.json")) as unknown as { lastSession: string }).lastSession).toBe(SESSION);
  });

  it("builds and reads the header's requests", () => {
    expect(request("6", { type: "settingsFile", scope: "project", projectDirectory: "/home/user/demo" })).toEqual(
      fixture("settings-file-request.json"),
    );
    expect((parseReply(fixture("settings-file-reply.json")) as unknown as SettingsFileReply).file).toEqual({
      path: "/home/user/demo/.hole/settings.json",
      exists: false,
    });
    expect((parseReply(fixture("checkout-reply.json")) as unknown as CheckoutReply).checkout).toBe("externalWorktree");
    expect((parseReply(fixture("open-file-reply.json")) as unknown as OpenFileReply).opened).toBe("copied");
    expect(request("8", { type: "openUrl", url: "https://example.com/docs?page=2#top" })).toEqual(
      fixture("open-url-request.json"),
    );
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

  it("reads the showFavourites event of the fixture, with or without a token", () => {
    expect(parseEvent(fixture("show-favourites-event.json"))).toEqual({
      hole: 1,
      kind: "event",
      type: "showFavourites",
      origin: "tw2",
    });
    expect(parseEvent({ hole: 1, kind: "event", type: "showFavourites", origin: null })).not.toBeNull();
    expect(parseEvent({ hole: 1, kind: "event", type: "showFavourites", origin: 7 })).toBeNull();
  });

  it("builds and reads the note messages of the fixtures", () => {
    const references = [{ file: "/home/user/demo/src/main.rs", firstLine: 12, lastLine: 18 }];
    const note = "Why does this loop\nnever end?";
    expect(request("9", { type: "sendNote", origin: "a1b2c3d4e5f6", instanceId: "r8tq2c", references, note })).toEqual(
      fixture("send-note-request.json"),
    );
    expect(parseEvent(fixture("note-requested-event.json"))).toMatchObject({
      type: "noteRequested",
      projectRoot: "/home/user/demo",
      origin: "a1b2c3d4e5f6",
      references,
    });
    expect(parseEvent(fixture("note-requested-files-event.json"))).toMatchObject({
      type: "noteRequested",
      references: [{ file: "/home/user/demo/src/main.rs" }, { file: "/home/user/demo/docs/" }],
    });
    expect(parseEvent({ hole: 1, kind: "event", type: "noteRequested", projectRoot: 3, references })).toBeNull();
    expect(parseEvent(fixture("send-note-event.json"))).toMatchObject({ type: "sendNote", instanceId: "r8tq2c", references, note });
    const half = { file: "/a", firstLine: 3 };
    expect(parseEvent({ hole: 1, kind: "event", type: "noteRequested", origin: "x", references: [half] })).toBeNull();
    expect(parseEvent({ hole: 1, kind: "event", type: "noteRequested", origin: "x", references: [] })).toBeNull();
    expect(parseEvent({ hole: 1, kind: "event", type: "noteRequested", origin: "x", reference: references[0] })).toBeNull();
    expect(parseEvent({ hole: 1, kind: "event", type: "noteRequested", origin: null, references })).not.toBeNull();
    expect(parseEvent({ hole: 1, kind: "event", type: "sendNote", instanceId: "r8tq2c", references, note: 3 })).toBeNull();
  });
});
