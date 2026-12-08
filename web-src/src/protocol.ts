/**
 * The messages between the pages and the plugin code, mirrored from `crates/hole-plugin/src/protocol.rs`.
 * Both test suites parse the fixtures in `tests/protocol/`, so the two definitions cannot drift.
 *
 * The page channel also carries the host's own protocols keyed by `op` (`pty-spawn`, `pty-data`, …), so a
 * plugin message never has an `op` key: it is `{ hole: 1, kind, id?, type?, … }`, and anything without
 * `hole: 1` is not the plugin's.
 */

export const PROTOCOL_VERSION = 1;

export type Request = { type: "probe" } | { type: "list"; instanceId?: string };

export type RequestMessage = Request & { hole: 1; kind: "request"; id: string };

export type CapabilityStatus = "supported" | "unsupported" | "unavailable" | "notFound";

export interface HoleCapability {
  status: CapabilityStatus;
  /** The reason for the user, empty when supported. */
  message: string;
  /** `2.8.0` or `development`; null when the probe could not tell. */
  version: string | null;
}

export type InstanceStatus = "starting" | "running" | "stopping" | "unknown";

export interface InstanceFlags {
  debug: boolean;
  rebuild: boolean;
  unrestricted: boolean;
  dumpNetworkAccess: boolean;
  withDocker: boolean;
}

export interface InstanceInfo {
  instanceId: string;
  instanceName: string;
  status: InstanceStatus;
  agent: string;
  profile: string;
  projectPath: string;
  projectName: string;
  /** RFC 3339; null when Hole reported none. */
  startedAt: string | null;
  uptimeSeconds: number;
  docker: boolean;
  networks: string[];
  settings: string[];
  settingsFiles: string[];
  flags: InstanceFlags;
  pid: number;
  version: string;
  runtimeEntryCount: number;
}

export interface ProbeReply {
  capability: HoleCapability;
}

export interface ListReply {
  instances: InstanceInfo[];
}

/** A reply of the code: the payload of the request's type, or an error. */
export type Reply<T> = { hole: 1; kind: "reply"; id: string } & ({ ok: true } & T | { ok: false; error: string });

/** Builds a request message. */
export function request(id: string, body: Request): RequestMessage {
  return { hole: PROTOCOL_VERSION, kind: "request", id, ...body };
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * Narrows a message from the code to a plugin reply; `null` for anything else (the host's `op`
 * messages, events, a newer protocol). The payload is checked by the caller that knows the request.
 */
export function parseReply(value: unknown): Reply<Record<string, unknown>> | null {
  if (!isObject(value) || value.hole !== PROTOCOL_VERSION || value.kind !== "reply") {
    return null;
  }
  if (typeof value.id !== "string" || typeof value.ok !== "boolean") {
    return null;
  }
  if (!value.ok && typeof value.error !== "string") {
    return null;
  }
  return value as Reply<Record<string, unknown>>;
}
