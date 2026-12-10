/**
 * The messages between the pages and the plugin code, mirrored from `crates/hole-plugin/src/protocol.rs`.
 * Both test suites parse the fixtures in `tests/protocol/`, so the two definitions cannot drift.
 *
 * The page channel also carries the host's own protocols keyed by `op` (`pty-spawn`, `pty-data`, …), so a
 * plugin message never has an `op` key: it is `{ hole: 1, kind, id?, type?, … }`, and anything without
 * `hole: 1` is not the plugin's.
 */

export const PROTOCOL_VERSION = 1;

export type StartMode = "agent" | "debug";

export type Level = "info" | "warning" | "error";

export interface Library {
  path: string;
  readWrite: boolean;
}

/** Everything the user chooses for one start (`SandboxConfig` in `hole-core`). */
export interface SandboxConfig {
  agent: string;
  profile: string;
  projectPath: string;
  withDocker: boolean;
  unrestrictedNetwork: boolean;
  trustProject: boolean;
  dumpNetworkAccess: boolean;
  rebuild: boolean;
  updateAgents: boolean;
  imagePaste: boolean;
  libraries: Library[];
  agentArgs: string;
}

/** The values a fresh New Sandbox dialog opens with (`SandboxConfig::default`). */
export function defaultConfig(): SandboxConfig {
  return {
    agent: "claude",
    profile: "",
    projectPath: ".",
    withDocker: false,
    unrestrictedNetwork: false,
    trustProject: false,
    dumpNetworkAccess: false,
    rebuild: false,
    updateAgents: false,
    imagePaste: true,
    libraries: [],
    agentArgs: "",
  };
}

/** `agent` or `agent:profile`, as `hole start` takes it. */
export function agentSpec(config: SandboxConfig): string {
  const agent = config.agent.trim();
  const profile = config.profile.trim();
  return profile ? `${agent}:${profile}` : agent;
}

export type Request =
  | { type: "probe" }
  | { type: "list"; instanceId?: string }
  | {
      type: "prepareStart";
      config: SandboxConfig;
      mode: StartMode;
      restart: boolean;
      tracking?: TrackingRequest;
      /** The variable names a PTY of the page has; absent when the page could not list them. */
      inheritedEnv?: string[];
    }
  | { type: "sessionOffer"; config: SandboxConfig; mode: StartMode; open: OpenTab[] }
  | { type: "setConsent"; agent: AgentKind; track: boolean }
  | { type: "dismissOlderHole" }
  | { type: "recheckHole" }
  | { type: "notify"; level: Level; title: string; body: string }
  | { type: "checkout"; directory: string }
  | { type: "settingsFile"; scope: Scope; projectDirectory: string }
  | { type: "createSettingsFile"; scope: Scope; projectDirectory: string }
  | { type: "openFile"; path: string; line?: number; column?: number }
  | { type: "openUrl"; url: string }
  | { type: "copyFromSandbox"; text: string; title: string }
  | { type: "copyTooLarge"; title: string }
  | { type: "pasteImage"; instanceId: string; name: string; data: string }
  | { type: "cleanupFolders"; instanceId: string; agent?: AgentKind }
  | { type: "sweepFolders" }
  | { type: "pathStates"; paths: string[] }
  | { type: "copy"; text: string }
  | { type: "worktrees" }
  | { type: "formChecks"; config: SandboxConfig }
  | { type: "preview"; config: SandboxConfig }
  | { type: "pickDirectory"; title: string; initial?: string }
  | { type: "isDirectory"; path: string }
  | { type: "favourites" }
  | { type: "saveFavourites"; project: unknown; global: unknown }
  | { type: "recentFolders" }
  | { type: "saveRecentFolders"; folders: unknown }
  | { type: "openDialog"; dialog: DialogId; state?: unknown }
  | { type: "dialogState"; dialog: DialogId }
  | { type: "startSandbox"; config: SandboxConfig; mode: StartMode; origin?: string }
  | { type: "startInPickedFolder"; title: string; config: SandboxConfig; mode: StartMode; origin?: string }
  | { type: "projectRoot" }
  | {
      type: "modify";
      operation: "list" | "listBlocked" | "add" | "remove";
      projectDirectory: string;
      instanceId: string;
      setting: NetworkSetting;
      values?: string[];
    }
  | { type: "networkFiles"; projectDirectory: string; setting: NetworkSetting; agentSpec?: string }
  | { type: "editEntries"; scope: Scope; projectDirectory: string; setting: NetworkSetting; values: string[]; remove: boolean }
  | { type: "libraryFiles"; projectDirectory: string; agentSpec?: string }
  | {
      type: "editLibrary";
      scope: Scope;
      projectDirectory: string;
      edit: "add" | "change" | "remove";
      hostPath: string;
      mountPath?: string;
      readWrite?: boolean;
    }
  | { type: "offerRestartOnClose"; dialog: DialogId; instanceId: string | null }
  | { type: "pageState"; key: string }
  | { type: "savePageState"; key: string; value: unknown }
  | { type: "sendNote"; origin: string; instanceId: string; references: NoteReference[]; note: string };

/**
 * What a note refers to (`NoteReference` in `protocol.rs`): the lines of a file (1-based), or a whole file or folder
 * without lines (a folder's path ends with `/`).
 */
export interface NoteReference {
  file: string;
  firstLine?: number;
  lastLine?: number;
}

/** The longest note in UTF-16 code units (`NOTE_MAX_UTF16` in `hole_core::note`). */
export const NOTE_MAX_UTF16 = 8 * 1024;

/** The plugin's dialogs (`[[contributes.dialogs]]`). */
export type DialogId = "new-sandbox" | "edit-favourites" | "network" | "libraries" | "send-note";

/**
 * The page state *Hole: Start Favourite…* leaves (`{ at }`, milliseconds since the epoch) for a tool window page
 * that loads after its `showFavourites` event; older than the TTL it is stale.
 */
export const FAVOURITES_REQUEST = "favourites-request";
export const FAVOURITES_REQUEST_TTL_MS = 10_000;

export interface WorktreesReply {
  projectRoot: string | null;
  worktrees: Worktree[];
}

export interface PreviewReply {
  start: string;
  debug: string;
}

/** An event of the code to a page. */
export type PluginEvent =
  | { hole: 1; kind: "event"; type: "favouritesChanged" }
  | { hole: 1; kind: "event"; type: "startSandbox"; config: SandboxConfig; mode: StartMode; origin?: string | null }
  | { hole: 1; kind: "event"; type: "offerRestart"; instanceId: string }
  | { hole: 1; kind: "event"; type: "showFavourites"; origin?: string | null }
  | { hole: 1; kind: "event"; type: "noteRequested"; projectRoot?: string | null; origin?: string | null; references: NoteReference[] }
  | { hole: 1; kind: "event"; type: "sendNote"; origin: string; instanceId: string; references: NoteReference[]; note: string };

function isReference(value: unknown): value is NoteReference {
  if (typeof value !== "object" || value === null) return false;
  const r = value as Record<string, unknown>;
  const lines =
    (Number.isInteger(r.firstLine) && Number.isInteger(r.lastLine)) || (r.firstLine === undefined && r.lastLine === undefined);
  return typeof r.file === "string" && lines;
}

/** At least one reference, each one valid. */
export function isReferences(value: unknown): value is NoteReference[] {
  return Array.isArray(value) && value.length > 0 && value.every(isReference);
}

/** Narrows a message from the code to a plugin event; null for anything else. */
export function parseEvent(value: unknown): PluginEvent | null {
  if (typeof value !== "object" || value === null) return null;
  const m = value as Record<string, unknown>;
  if (m.hole !== PROTOCOL_VERSION || m.kind !== "event") return null;
  if (m.type === "favouritesChanged") return m as PluginEvent;
  if (m.type === "offerRestart" && typeof m.instanceId === "string") return m as PluginEvent;
  if (m.type === "showFavourites" && (m.origin === undefined || m.origin === null || typeof m.origin === "string")) {
    return m as PluginEvent;
  }
  if (
    m.type === "noteRequested" &&
    (m.projectRoot === undefined || m.projectRoot === null || typeof m.projectRoot === "string") &&
    (m.origin === undefined || m.origin === null || typeof m.origin === "string") &&
    isReferences(m.references)
  ) {
    return m as PluginEvent;
  }
  if (
    m.type === "sendNote" &&
    typeof m.origin === "string" &&
    typeof m.instanceId === "string" &&
    typeof m.note === "string" &&
    isReferences(m.references)
  ) {
    return m as PluginEvent;
  }
  if (m.type === "startSandbox" && typeof m.config === "object" && m.config !== null && (m.mode === "agent" || m.mode === "debug")) {
    return m as PluginEvent;
  }
  return null;
}

export type Scope = "global" | "project";

/** One entry of `git worktree list --porcelain` (`Worktree` in `hole-core`). */
export interface Worktree {
  path: string;
  head: string | null;
  branch: string | null;
  bare: boolean;
  detached: boolean;
  locked: boolean;
  prunable: boolean;
}

/** The git checkout a project directory lies in. */
export type Checkout = "none" | "main" | "worktree" | "external" | "externalWorktree";

export interface CheckoutReply {
  checkout: Checkout;
}

export interface SettingsFile {
  path: string;
  exists: boolean;
}

/** A failure has been shown to the user by the code. */
export interface SettingsFileReply {
  file: SettingsFile;
}

export interface OpenFileReply {
  opened: "editor" | "external" | "copied" | "no";
}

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

/** One effective entry of a network setting (`hole modify … list`). */
export interface NetworkEntry {
  entry: string;
  /** `settings`, `agent:<name>` or `runtime`. */
  source: string;
}

/** A name the gateway refused (`hole modify … list-blocked`). */
export interface BlockedName {
  name: string;
  count: number;
  firstSeen: string | null;
  lastSeen: string | null;
}

export type NetworkSetting = "network.allow" | "network.hostGatewayDomains";

export interface ModifyReply {
  entries?: NetworkEntry[];
  blocked?: BlockedName[];
  /** Hole's failure: `invalid`, `notRunning`, `olderHole`, `applyFailed`, `other`. */
  failure?: { failure: string; message: string };
}

/** A settings file as the Network and Libraries dialogs see it. */
export interface FileState {
  path: string | null;
  exists: boolean;
  /** Why it counts as empty; null when it was read. */
  problem: string | null;
  /** Why the plugin may not write it; null when it may. */
  notWritable: string | null;
}

export interface NetworkFiles {
  global: FileState;
  project: FileState;
  globalEntries: string[];
  projectEntries: string[];
  profileEntries: string[];
}

export interface SettingsLibrary {
  hostPath: string;
  mountPath: string;
  readWrite: boolean;
  valid: boolean;
  origin: "global" | "project" | "projectOverridesGlobal";
}

export interface LibraryFiles {
  global: FileState;
  project: FileState;
  merged: SettingsLibrary[];
  profile: { hostPath: string; mountPath: string; readWrite: boolean }[];
  home: string | null;
}

export interface ListReply {
  instances: InstanceInfo[];
}

/**
 * The terminal program of a start. A failed `prepareStart` has already been shown to the user by the code;
 * the page only starts nothing.
 */
export interface PrepareStartReply {
  program: string;
  args: string[];
  env: Record<string, string>;
  /** The login-shell variables the PTY lacks, added to `env`. They may hold secrets: never logged or kept. */
  shellEnv: Record<string, string>;
  instanceId: string;
  /** Absolute; null when the code could not resolve it. */
  projectDirectory: string | null;
  /** The host folder mounted for pasted images; null without image paste. */
  pasteFolder: string | null;
  /** Why the sandbox starts without image paste although it is on. */
  pasteOff: string | null;
  /** The session tracking of the start; null when it is not tracked. */
  tracking: TrackingReply | null;
  /** Why a start the user wants tracked is not (shown in the tab). */
  trackingOff: string | null;
}

/** The agents whose sessions the plugin tracks. */
export type AgentKind = "claude" | "codex";

/** Which session a tracked start begins in. */
export type TrackingRequest =
  | { policy: "new" }
  | { policy: "resume"; sessionId: string }
  /** A restart: the session the exited attempt was running, when it can be resumed. */
  | {
      policy: "continue";
      exitedSession?: string | null;
      exitedResumeFailed?: boolean;
      /** The attempt still runs: the code reads the session its hook reported last. */
      runningInstance?: string | null;
    };

export interface TrackingReply {
  agent: AgentKind;
  /** The session the start resumes, null for a new one. */
  resumeId: string | null;
  /** The hook folder was made: the start reports its sessions. */
  hooked: boolean;
}

/** A running tracked tab, for *(open in another tab)*. */
export interface OpenTab {
  instanceId: string;
  resumeId?: string | null;
}

/** One session of an agent in a project. The texts are whatever the user typed: shown as plain text. */
export interface SessionSummary {
  id: string;
  title: string | null;
  firstPrompt: string;
  gitBranch: string | null;
  /** Seconds since the epoch. */
  lastActivity: number;
}

export type SessionOfferReply =
  | { state: "off"; reason: string | null; olderHole: boolean }
  | { state: "consent"; agent: AgentKind; question: string; reason: string }
  | { state: "offer"; agent: AgentKind; sessions: SessionSummary[]; openElsewhere: string[] };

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
