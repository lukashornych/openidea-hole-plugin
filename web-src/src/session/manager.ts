/**
 * The sandbox tabs of the tool window and the lifecycle of each: start, exit, restart, close.
 *
 * The page owns the sandboxes: each tab runs `hole start` as the program of a PTY session of this frame.
 * The code only prepares a start (`prepareStart`: probe, settings, arguments). Lifecycle per tab:
 *
 * ```
 * starting --(hole list: running)--> running --(hole list: stopping)--> stopping
 * any live state --(program ended with 0)--> tab closed
 *                --(program ended otherwise, a host error, or gone from hole list)--> exited
 * running | exited --(restart: prepared first; the old program is ended only then)--> starting (new ID)
 * any --(close)--> tab closed (the program is ended at once)
 * ```
 *
 * A session the page ends sends nothing more; a session the host ends without telling (a status change of
 * the plugin, a page reload) is noticed by its instance disappearing from `hole list`.
 */
import type {
  AgentKind,
  Checkout,
  InstanceInfo,
  Level,
  OpenTab,
  PrepareStartReply,
  SandboxConfig,
  StartMode,
  TrackingReply,
  TrackingRequest,
} from "../protocol";
import type { PtyHandlers, SpawnRequest } from "../terminal/ptyClient";
import type { MetadataPoller } from "./poller";
import { projectFolder } from "./presentation";
import * as Staged from "./staged";
import { TabHistory } from "./tabHistory";

/** At most this many PTY sessions per plugin and window (the IDE's limit). */
export const MAX_SANDBOXES = 8;
/** How long a `pty-exit` may come after the instance left `hole list` before the tab counts as ended. */
export const GONE_GRACE_MS = 5_000;
/** Pause between ending the old program and spawning the new one, so the IDE has released its slot. */
export const KILL_SETTLE_MS = 200;
/** Output of an attempt kept to recognise Hole's refusal of the instance ID. */
export const EARLY_OUTPUT_LIMIT = 16 * 1024;

export type TabState = "starting" | "running" | "stopping" | "exited";

/** What the manager needs of the code. */
export interface StartServices {
  /** Prepares a start; null when nothing may start (the code has told the user why). */
  prepare(
    config: SandboxConfig,
    mode: StartMode,
    restart: boolean,
    tracking?: TrackingRequest,
  ): Promise<PrepareStartReply | null>;
  /**
   * Asks what a new start needs (consent, the session popup): the tracking of the start, undefined for an
   * untracked one, null when the user chose to start nothing.
   */
  chooseSession?(config: SandboxConfig, mode: StartMode, open: OpenTab[]): Promise<TrackingRequest | null | undefined>;
  notify(level: Level, title: string, body: string): void;
  /** The IDE refused a start's login-shell variables: later starts go without them. */
  shellEnvRefused?(): void;
  /** The git checkout of a project directory, for the header; `none` when unknown. */
  checkout?(directory: string): Promise<Checkout>;
  /**
   * The program of an instance has ended: its folders (paste, session) go. With `agent` the session its hook
   * reported last is read first.
   */
  cleanup?(instanceId: string, agent?: AgentKind): Promise<string | null | undefined> | void;
}

/** The PTY bridge (`PtyClient`). */
export interface Pty {
  spawn(sessionId: string, request: SpawnRequest, handlers: PtyHandlers): boolean;
  input(sessionId: string, data: string): void;
  resize(sessionId: string, cols: number, rows: number): void;
  kill(sessionId: string): void;
}

/** The terminals of the tabs (xterm.js in the page). */
export interface Terminals {
  write(tabId: string, data: string): void;
  /** Clears the terminal for a new program (restart). */
  reset(tabId: string): void;
  dispose(tabId: string): void;
  /** The current size, for the spawn. */
  size(tabId: string): { cols: number; rows: number };
}

/** A read-only view of one tab for the UI. */
export interface TabView {
  id: string;
  config: SandboxConfig;
  mode: StartMode;
  state: TabState;
  instanceId: string;
  /** The last metadata of `hole list`, undefined until Hole has reported the instance. */
  info?: InstanceInfo;
  /** For `exited`: the exit code, null when unknown (ended by the host or gone from `hole list`). */
  exitCode?: number | null;
  agentTitle: string;
  /** The absolute project directory, null until known. */
  projectDirectory: string | null;
  /** Since when a restart is being prepared (ms since the epoch), undefined when none is. */
  restartingSince?: number;
  /** Pill changes waiting for the next restart of the tab. */
  staged: Staged.StagedChanges;
  /** The git checkout of the project directory (`none` until known). */
  checkout: Checkout;
  /** The paste folder of the running program; undefined without image paste. */
  pasteFolder?: string;
  /** Why image paste is off for the running program although the config has it. */
  pasteOff?: string;
  /** The session tracking of the program; undefined when it is not tracked. */
  tracking?: TrackingReply;
}

interface Tab extends TabView {
  sessionId?: string;
  seen: boolean;
  retried: boolean;
  earlyOutput: string;
  closed: boolean;
  /** The exit code of a program that ended while a restart was being prepared. */
  exitDuringRestart?: number | null;
  /**
   * Counts the tab's operations (start, retry, restart, close): an operation that awaited something goes on
   * only while no other one began meanwhile.
   */
  generation: number;
  /** A retry or the pause before a respawn is under way: the tab holds a session slot and cannot restart. */
  pending: boolean;
  unsubscribe?: () => void;
  goneTimer?: ReturnType<typeof setTimeout>;
  /** What a restart continues: the session the ended attempt ran (read when its folders went). */
  exited?: Promise<ExitedSession>;
  /** The ended attempt ended by itself with an error (not by the page). */
  failedByItself: boolean;
  /** The running attempt's start without the login-shell variables, should the IDE refuse them. */
  withoutShellEnv?: PrepareStartReply;
  /** The IDE's refusal of the variables, told once the start without them has run. */
  shellEnvRefusal?: string;
}

/** The session an ended attempt was running. */
interface ExitedSession {
  session?: string;
  /** It resumed a session and failed before its hook reported anything. */
  resumeFailed: boolean;
}

/** Whether Hole refused the instance ID (in use, or leftovers of an abandoned sandbox); such a start is retried once. */
export function reportsInstanceIdConflict(output: string, instanceId: string): boolean {
  const prefix = `instance ID '${instanceId}' `;
  return output.includes(`${prefix}is already in use`) || output.includes(`${prefix}has leftovers of an abandoned sandbox`);
}

export class SessionManager {
  private tabs: Tab[] = [];
  private selectedId?: string;
  private readonly history = new TabHistory<string>();
  private readonly listeners = new Set<() => void>();
  private nextTab = 1;
  private nextAttempt = 1;
  private pendingStarts = 0;
  private shellEnvRefusalTold = false;

  constructor(
    private readonly services: StartServices,
    private readonly pty: Pty,
    private readonly poller: MetadataPoller,
    private readonly terminals: Terminals,
    private readonly now: () => number = Date.now,
  ) {}

  /** Calls `listener` after every change; returns the unsubscribe function. */
  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  views(): TabView[] {
    return this.tabs.map((tab) => ({
      id: tab.id,
      config: tab.config,
      mode: tab.mode,
      state: tab.state,
      instanceId: tab.instanceId,
      info: tab.info,
      exitCode: tab.exitCode,
      agentTitle: tab.agentTitle,
      projectDirectory: tab.projectDirectory,
      restartingSince: tab.restartingSince,
      staged: tab.staged,
      checkout: tab.checkout,
      pasteFolder: tab.pasteFolder,
      pasteOff: tab.pasteOff,
      tracking: tab.tracking,
    }));
  }

  selected(): string | undefined {
    return this.selectedId;
  }

  /** Whether a start is being prepared (the UI does not offer another one meanwhile). */
  isStarting(): boolean {
    return this.pendingStarts > 0;
  }

  /** Starts a sandbox in a new tab; nothing opens when the code refuses the start. */
  async start(config: SandboxConfig, mode: StartMode): Promise<void> {
    if (!this.hasRoom()) return;
    this.pendingStarts++;
    this.changed();
    let prepared: PrepareStartReply | null;
    try {
      const tracking = await this.services.chooseSession?.(config, mode, this.openTabs());
      if (tracking === null) return;
      prepared = await this.services.prepare(config, mode, false, tracking);
    } finally {
      this.pendingStarts--;
      this.changed();
    }
    if (!prepared) return;
    const tab: Tab = {
      id: String(this.nextTab++),
      config,
      mode,
      state: "starting",
      instanceId: prepared.instanceId,
      agentTitle: "",
      projectDirectory: prepared.projectDirectory,
      seen: false,
      retried: false,
      earlyOutput: "",
      closed: false,
      generation: 0,
      pending: false,
      staged: Staged.NONE,
      checkout: "none",
      failedByItself: false,
    };
    this.tabs.push(tab);
    this.select(tab.id);
    this.launch(tab, prepared);
  }

  select(tabId: string): void {
    if (!this.find(tabId)) return;
    this.selectedId = tabId;
    this.history.selected(tabId);
    this.changed();
  }

  /** Closes a tab; a live program is ended at once and Hole tears the sandbox down in the background. */
  close(tabId: string): void {
    const tab = this.find(tabId);
    if (!tab) return;
    tab.closed = true;
    tab.generation++;
    if (tab.sessionId) this.pty.kill(tab.sessionId);
    this.endAttempt(tab);
    this.remove(tab);
  }

  /**
   * Restarts a running or exited tab with a new instance ID, in the same tab and mode. The start is
   * prepared first: when the code refuses it, a running sandbox is left alone and an exited one stays
   * exited. Returns false when the tab cannot be restarted now (starting, stopping, or a restart pending).
   */
  restart(tabId: string): boolean {
    const tab = this.find(tabId);
    if (
      !tab ||
      tab.restartingSince !== undefined ||
      tab.pending ||
      (tab.state !== "running" && tab.state !== "exited")
    ) {
      return false;
    }
    // an exited tab holds no session slot: it needs a free one, like a new start
    if (tab.state === "exited" && !this.hasRoom()) return false;
    tab.restartingSince = this.now();
    tab.exitDuringRestart = undefined;
    this.changed();
    // every restart of the tab takes the staged pill changes
    void this.restartPrepared(tab, Staged.apply(tab.staged, tab.config));
    return true;
  }

  /** A click on the Docker pill of a running sandbox: stages Docker-in-Docker toggled. */
  toggleDocker(tabId: string): void {
    const tab = this.find(tabId);
    if (tab?.state !== "running" || !tab.info) return;
    tab.staged = Staged.toggleDocker(tab.staged, tab.info.docker);
    this.changed();
  }

  /** A click on the Network pill of a running sandbox: stages unrestricted network toggled. */
  toggleUnrestricted(tabId: string): void {
    const tab = this.find(tabId);
    if (tab?.state !== "running" || !tab.info) return;
    tab.staged = Staged.toggleUnrestricted(tab.staged, tab.info.flags.unrestricted);
    this.changed();
  }

  /** The terminal title the agent set (OSC 0/2). */
  setAgentTitle(tabId: string, title: string): void {
    const tab = this.find(tabId);
    if (!tab || tab.agentTitle === title) return;
    tab.agentTitle = title;
    this.changed();
  }

  /** Keyboard input of the tab's terminal. */
  input(tabId: string, data: string): void {
    const tab = this.find(tabId);
    if (tab?.sessionId) this.pty.input(tab.sessionId, data);
  }

  /** The tab's terminal changed its size. */
  resize(tabId: string, cols: number, rows: number): void {
    const tab = this.find(tabId);
    if (tab?.sessionId) this.pty.resize(tab.sessionId, cols, rows);
  }

  /** The folder name shown for the tab: the project directory, else Hole's, else the typed path. */
  static folderOf(tab: TabView): string {
    return projectFolder(tab.projectDirectory ?? tab.info?.projectPath ?? tab.config.projectPath);
  }

  private async restartPrepared(tab: Tab, config: SandboxConfig): Promise<void> {
    const generation = ++tab.generation;
    let prepared: PrepareStartReply | null = null;
    try {
      prepared = await this.services.prepare(config, tab.mode, true, await this.continued(tab));
    } catch (e) {
      console.error(e);
    }
    if (tab.closed || tab.generation !== generation) return;
    tab.restartingSince = undefined;
    if (!prepared) {
      if (!tab.sessionId && tab.state !== "exited") {
        // the program ended while the restart was prepared: as if no restart had been asked for
        if (tab.exitDuringRestart === 0) {
          this.remove(tab);
          return;
        }
        this.exited(tab, tab.exitDuringRestart ?? null);
      }
      this.changed();
      return;
    }
    const killed = tab.sessionId !== undefined;
    if (killed) {
      this.pty.kill(tab.sessionId!);
      this.endAttempt(tab);
      tab.state = "starting";
      tab.exitCode = undefined;
      tab.pending = true;
      this.changed();
      await delay(KILL_SETTLE_MS);
      tab.pending = false;
      if (tab.closed || tab.generation !== generation) return;
    }
    tab.config = config;
    tab.agentTitle = "";
    tab.retried = false;
    this.launch(tab, prepared, true);
  }

  /** Runs a prepared start in the tab; `fresh` clears the terminal once the program is spawned. */
  private launch(tab: Tab, prepared: PrepareStartReply, fresh = false): void {
    if (tab.sessionId) {
      // never two programs in one tab
      this.pty.kill(tab.sessionId);
      this.endAttempt(tab);
    }
    const sessionId = `t${tab.id}-${this.nextAttempt++}`;
    tab.instanceId = prepared.instanceId;
    tab.projectDirectory = prepared.projectDirectory ?? tab.projectDirectory;
    const previousState = tab.state;
    const previousCode = tab.exitCode;
    tab.sessionId = sessionId;
    tab.state = "starting";
    tab.info = undefined;
    tab.pasteFolder = prepared.pasteFolder ?? undefined;
    tab.pasteOff = tab.config.imagePaste ? (prepared.pasteOff ?? undefined) : undefined;
    tab.tracking = prepared.tracking ?? undefined;
    tab.exited = undefined;
    tab.failedByItself = false;
    tab.seen = false;
    tab.earlyOutput = "";
    tab.shellEnvRefusal = undefined;
    const shellEnv = prepared.shellEnv ?? {};
    tab.withoutShellEnv = Object.keys(shellEnv).length ? { ...prepared, shellEnv: {}, trackingOff: null } : undefined;
    const size = this.terminals.size(tab.id);
    const handlers: PtyHandlers = {
      data: (data) => this.output(tab, sessionId, data),
      exit: (code) => void this.programExited(tab, sessionId, code),
      error: (message) => this.programFailed(tab, sessionId, message),
    };
    const request: SpawnRequest = {
      program: prepared.program,
      args: prepared.args,
      env: { ...shellEnv, ...prepared.env },
      cols: size.cols,
      rows: size.rows,
    };
    const previousExit = previousState === "exited" ? previousCode : null;
    if (!this.pty.spawn(sessionId, request, handlers)) {
      tab.sessionId = undefined;
      // a relaunch that could not start keeps the old exit code
      this.exited(tab, previousExit ?? null);
      this.services.notify("error", "Hole sandbox not started", "The Hole process could not be started: invalid command.");
      this.changed();
      return;
    }
    if (fresh) this.terminals.reset(tab.id);
    if (prepared.trackingOff) this.terminals.write(tab.id, `\u001b[2mSession tracking is off: ${prepared.trackingOff}.\u001b[0m\r\n`);
    tab.exitCode = undefined;
    // a staged change the new program started with is applied
    tab.staged = Staged.without(tab.staged, tab.config);
    tab.unsubscribe = this.poller.subscribe(prepared.instanceId, (info) => this.metadata(tab, sessionId, info));
    this.changed();
  }

  private output(tab: Tab, sessionId: string, data: string): void {
    if (tab.sessionId !== sessionId) return;
    tab.withoutShellEnv = undefined;
    if (tab.shellEnvRefusal !== undefined) {
      // only now is it known that the variables, not the start itself, were refused
      if (!this.shellEnvRefusalTold) {
        this.shellEnvRefusalTold = true;
        this.services.notify(
          "warning",
          "Hole sandbox started without your shell variables",
          `The IDE refused to add the variables of your login shell (${tab.shellEnvRefusal}), so the sandbox does not see them. File › Reload Environment adds them to new sandboxes.`,
        );
      }
      tab.shellEnvRefusal = undefined;
    }
    if (tab.earlyOutput.length < EARLY_OUTPUT_LIMIT) {
      tab.earlyOutput = (tab.earlyOutput + data).slice(0, EARLY_OUTPUT_LIMIT);
    }
    this.terminals.write(tab.id, data);
  }

  private async programExited(tab: Tab, sessionId: string, code: number | null): Promise<void> {
    if (tab.sessionId !== sessionId) return;
    tab.failedByItself = code !== 0;
    this.endAttempt(tab);
    if (tab.restartingSince !== undefined) {
      // the restart goes on: it starts a new program anyway
      tab.exitDuringRestart = code;
      this.changed();
      return;
    }
    if (code === 0) {
      this.remove(tab);
      return;
    }
    if (!tab.retried && reportsInstanceIdConflict(tab.earlyOutput, tab.instanceId)) {
      // Hole refused the instance ID before the agent ran: the same start again with a new one
      tab.retried = true;
      tab.pending = true;
      const generation = ++tab.generation;
      let prepared: PrepareStartReply | null = null;
      // the retry keeps the session the attempt started in
      const resume = tab.tracking?.resumeId;
      const tracking: TrackingRequest | undefined = tab.tracking
        ? resume
          ? { policy: "resume", sessionId: resume }
          : { policy: "new" }
        : undefined;
      try {
        prepared = await this.services.prepare(tab.config, tab.mode, false, tracking);
      } catch (e) {
        console.error(e);
      }
      tab.pending = false;
      if (tab.closed || tab.generation !== generation) return;
      if (prepared) {
        this.launch(tab, prepared);
        return;
      }
    }
    this.exited(tab, code);
    this.changed();
  }

  private programFailed(tab: Tab, sessionId: string, message: string): void {
    if (tab.sessionId !== sessionId) return;
    const withoutShellEnv = tab.withoutShellEnv;
    if (withoutShellEnv) {
      // the IDE may refuse a variable it has itself (or one it forbids): the same start without them; the
      // program never ran, so the attempt's folders stay
      tab.withoutShellEnv = undefined;
      tab.sessionId = undefined;
      tab.unsubscribe?.();
      tab.unsubscribe = undefined;
      this.services.shellEnvRefused?.();
      this.launch(tab, withoutShellEnv);
      if (tab.sessionId) tab.shellEnvRefusal = message;
      return;
    }
    const started = tab.earlyOutput.length > 0;
    tab.failedByItself = true;
    this.endAttempt(tab);
    if (tab.restartingSince !== undefined) {
      tab.exitDuringRestart = null;
    } else {
      this.exited(tab, null);
    }
    this.services.notify(
      "error",
      started ? "Hole sandbox ended" : "Hole sandbox not started",
      started ? `The sandbox's terminal ended: ${message}` : `The Hole process could not be started: ${message}`,
    );
    this.changed();
  }

  private metadata(tab: Tab, sessionId: string, info: InstanceInfo | undefined): void {
    if (tab.sessionId !== sessionId) return;
    if (info) {
      clearTimeout(tab.goneTimer);
      tab.goneTimer = undefined;
      const directoryChanged = tab.info?.projectPath !== info.projectPath;
      tab.seen = true;
      tab.info = info;
      if (directoryChanged) void this.lookUpCheckout(tab, info.projectPath);
      if (info.status === "running" && tab.state === "starting") tab.state = "running";
      else if (info.status === "stopping") tab.state = "stopping";
      this.changed();
    } else if (tab.seen && tab.goneTimer === undefined) {
      // gone from `hole list`: a normal end reports its exit shortly; a session the host ended never does
      tab.goneTimer = setTimeout(() => {
        tab.goneTimer = undefined;
        if (tab.sessionId !== sessionId) return;
        this.pty.kill(sessionId);
        this.endAttempt(tab);
        if (tab.restartingSince !== undefined) tab.exitDuringRestart = null;
        else this.exited(tab, null);
        this.changed();
      }, GONE_GRACE_MS);
    }
  }

  private async lookUpCheckout(tab: Tab, directory: string): Promise<void> {
    if (!this.services.checkout) return;
    let checkout: Checkout = "none";
    try {
      checkout = await this.services.checkout(directory);
    } catch {
      // the folder name is shown
    }
    if (tab.closed || tab.info?.projectPath !== directory) return;
    tab.checkout = checkout;
    this.changed();
  }

  private exited(tab: Tab, code: number | null): void {
    tab.state = "exited";
    tab.exitCode = code;
  }

  /**
   * The tracking of a restart: it continues the session the ended (or the running) attempt was running. A
   * restart never asks; the code tracks it when the user wants the agent tracked.
   */
  private async continued(tab: Tab): Promise<TrackingRequest | undefined> {
    if (tab.mode === "debug") return undefined;
    if (tab.sessionId !== undefined) {
      // a running attempt: its folder is still there, the code reads its last event itself
      return {
        policy: "continue",
        exitedSession: tab.tracking?.resumeId ?? null,
        exitedResumeFailed: false,
        runningInstance: tab.tracking?.hooked ? tab.instanceId : null,
      };
    }
    const exited = (await tab.exited) ?? { resumeFailed: false };
    return { policy: "continue", exitedSession: exited.session ?? null, exitedResumeFailed: exited.resumeFailed };
  }

  /** The running tracked tabs, for *(open in another tab)*. */
  private openTabs(): OpenTab[] {
    return this.tabs
      .filter((tab) => tab.sessionId !== undefined && tab.tracking)
      .map((tab) => ({ instanceId: tab.instanceId, resumeId: tab.tracking?.resumeId ?? null }));
  }

  /** Forgets the tab's program: no more output, exit or metadata of it reaches the tab. */
  private endAttempt(tab: Tab): void {
    if (tab.sessionId !== undefined) {
      const tracking = tab.tracking;
      const cleaned = this.services.cleanup?.(tab.instanceId, tracking?.hooked ? tracking.agent : undefined);
      if (tracking) {
        const failedByItself = tab.failedByItself;
        tab.exited = Promise.resolve(cleaned)
          .catch(() => undefined)
          .then((last) => ({
            // without an event the session it was started to resume counts (Codex reports a resume only with the first prompt)
            session: last ?? tracking.resumeId ?? undefined,
            // only a known "no event" (null) tells that a resumed run failed before its hook reported; an unknown
            // answer (undefined) keeps the session
            resumeFailed: failedByItself && last === null && !!tracking.resumeId,
          }));
      }
    }
    tab.pasteFolder = undefined;
    tab.sessionId = undefined;
    tab.withoutShellEnv = undefined;
    tab.shellEnvRefusal = undefined;
    tab.unsubscribe?.();
    tab.unsubscribe = undefined;
    clearTimeout(tab.goneTimer);
    tab.goneTimer = undefined;
  }

  private remove(tab: Tab): void {
    tab.closed = true;
    const index = this.tabs.indexOf(tab);
    if (index < 0) return;
    this.tabs.splice(index, 1);
    this.terminals.dispose(tab.id);
    if (this.selectedId === tab.id) {
      const previous = this.history.previous(tab.id);
      this.selectedId = previous ?? this.tabs[Math.min(index, this.tabs.length - 1)]?.id;
      if (this.selectedId) this.history.selected(this.selectedId);
    }
    this.history.remove(tab.id);
    this.changed();
  }

  /** Whether one more session fits; tells the user when not. */
  private hasRoom(): boolean {
    const live = this.tabs.filter(
      (tab) => tab.sessionId !== undefined || tab.restartingSince !== undefined || tab.pending,
    ).length;
    if (live + this.pendingStarts < MAX_SANDBOXES) return true;
    this.services.notify("warning", "Hole sandbox not started", "At most 8 sandboxes can run in one window.");
    return false;
  }

  private find(tabId: string): Tab | undefined {
    return this.tabs.find((tab) => tab.id === tabId);
  }

  private changed(): void {
    for (const listener of [...this.listeners]) listener();
  }
}

function delay(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
