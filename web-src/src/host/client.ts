/** Typed requests to the plugin's code, shared by the tool window and the dialogs. */
import { type Favourites, cleanFolders, fromStored, toStored } from "../favourites/model";
import type { FormChecks } from "../favourites/form";
import type {
  AgentKind,
  DialogId,
  OpenTab,
  SessionOfferReply,
  LibraryFiles,
  ModifyReply,
  NetworkFiles,
  NetworkSetting,
  Level,
  NoteReference,
  PreviewReply,
  SandboxConfig,
  Scope,
  SettingsFile,
  SettingsFileReply,
  StartMode,
  WorktreesReply,
} from "../protocol";
import type { Channel } from "./channel";

export class PluginClient {
  constructor(readonly channel: Channel) {}

  async favourites(): Promise<Favourites> {
    const reply = await this.channel.request<{ project: unknown; global: unknown }>({ type: "favourites" });
    if (!reply.ok) return { project: [], global: [] };
    return { project: fromStored(reply.project, "project"), global: fromStored(reply.global, "global") };
  }

  async saveFavourites(favourites: Favourites): Promise<boolean> {
    const reply = await this.channel.request({
      type: "saveFavourites",
      project: favourites.project.map(toStored),
      global: favourites.global.map(toStored),
    });
    return reply.ok;
  }

  async recentFolders(): Promise<string[]> {
    const reply = await this.channel.request<{ folders: unknown }>({ type: "recentFolders" });
    return reply.ok ? cleanFolders(reply.folders) : [];
  }

  async saveRecentFolders(folders: string[]): Promise<void> {
    await this.channel.request({ type: "saveRecentFolders", folders });
  }

  async worktrees(): Promise<WorktreesReply> {
    const reply = await this.channel.request<WorktreesReply>({ type: "worktrees" });
    return reply.ok ? reply : { projectRoot: null, worktrees: [] };
  }

  async formChecks(config: SandboxConfig): Promise<FormChecks | undefined> {
    const reply = await this.channel.request<FormChecks>({ type: "formChecks", config });
    return reply.ok ? reply : undefined;
  }

  async preview(config: SandboxConfig): Promise<PreviewReply> {
    const reply = await this.channel.request<PreviewReply>({ type: "preview", config });
    return reply.ok ? reply : { start: "—", debug: "—" };
  }

  async pickDirectory(title: string, initial?: string): Promise<string | undefined> {
    const reply = await this.channel.request<{ path: string | null }>({ type: "pickDirectory", title, initial });
    return reply.ok ? (reply.path ?? undefined) : undefined;
  }

  /** Whether a path is a directory; undefined when the plugin may not tell. */
  async isDirectory(path: string): Promise<boolean | undefined> {
    const reply = await this.channel.request<{ directory: boolean | null }>({ type: "isDirectory", path });
    return reply.ok ? (reply.directory ?? undefined) : undefined;
  }

  /** Opens a dialog; false (after telling the user) when it could not. */
  async openDialog(dialog: DialogId, state?: unknown): Promise<boolean> {
    try {
      const reply = await this.channel.request({ type: "openDialog", dialog, state: state ?? null });
      if (reply.ok) return true;
      this.notify("error", "Hole", `The dialog could not be opened: ${reply.error}`);
    } catch (e) {
      console.error(e);
    }
    return false;
  }

  async dialogState(dialog: DialogId): Promise<unknown> {
    const reply = await this.channel.request<{ state: unknown }>({ type: "dialogState", dialog });
    return reply.ok ? reply.state : null;
  }

  /**
   * Asks the tool window that opened the dialog (`origin`) to start a sandbox; false (after telling the user)
   * when the request did not get through.
   */
  async startSandbox(config: SandboxConfig, mode: StartMode, origin?: string): Promise<boolean> {
    try {
      const reply = await this.channel.request({ type: "startSandbox", config, mode, origin });
      if (reply.ok) return true;
      this.notify("error", "Hole sandbox not started", reply.error);
    } catch (e) {
      console.error(e);
    }
    return false;
  }

  /** Picks a folder in the code (the popup closes while the chooser is open) and starts there; the folder or undefined. */
  async startInPickedFolder(title: string, config: SandboxConfig, mode: StartMode, origin?: string): Promise<string | undefined> {
    const reply = await this.channel.request<{ path: string | null }>({ type: "startInPickedFolder", title, config, mode, origin });
    return reply.ok ? (reply.path ?? undefined) : undefined;
  }

  async projectRoot(): Promise<string | null> {
    const reply = await this.channel.request<{ projectRoot: string | null }>({ type: "projectRoot" });
    return reply.ok ? reply.projectRoot : null;
  }

  /**
   * The tool window a dialog starts sandboxes in: the one that opened it (`origin` of its state), else the
   * one used last (a dialog opened by a command).
   */
  async origin(state: unknown): Promise<string | undefined> {
    const origin = typeof state === "object" && state !== null ? (state as { origin?: unknown }).origin : undefined;
    if (typeof origin === "string") return origin;
    const last = await this.pageState("active-window").catch(() => null);
    return typeof last === "string" ? last : undefined;
  }

  notify(level: Level, title: string, body: string): void {
    this.channel.request({ type: "notify", level, title, body }).catch((e) => console.error(e));
  }

  async settingsFile(scope: Scope, projectDirectory: string): Promise<SettingsFile | undefined> {
    const reply = await this.channel.request<SettingsFileReply>({ type: "settingsFile", scope, projectDirectory });
    return reply.ok ? reply.file : undefined;
  }

  async createSettingsFile(scope: Scope, projectDirectory: string): Promise<SettingsFile | undefined> {
    const reply = await this.channel.request<SettingsFileReply>({ type: "createSettingsFile", scope, projectDirectory });
    return reply.ok ? reply.file : undefined;
  }

  async openFile(path: string, line?: number, column?: number): Promise<void> {
    await this.channel.request({ type: "openFile", path, line, column });
  }

  async openUrl(url: string): Promise<void> {
    await this.channel.request({ type: "openUrl", url });
  }

  copyFromSandbox(text: string, title: string): void {
    this.channel.request({ type: "copyFromSandbox", text, title }).catch(() => {});
  }

  copyTooLarge(title: string): void {
    this.channel.request({ type: "copyTooLarge", title }).catch(() => {});
  }

  /** Saves a pasted image into a sandbox's paste folder: its path in the sandbox, or the reason it failed. */
  async pasteImage(instanceId: string, name: string, data: string): Promise<{ path?: string; error?: string }> {
    try {
      const reply = await this.channel.request<{ path: string | null }>({ type: "pasteImage", instanceId, name, data });
      return reply.ok ? { path: reply.path ?? undefined } : { error: reply.error };
    } catch (e) {
      return { error: String(e) };
    }
  }

  /**
   * Removes the folders of an ended program; the session its hook reported last, when asked with `agent`: null
   * when it reported none, undefined when the code could not tell (an error, no answer in time).
   */
  async cleanupFolders(instanceId: string, agent?: AgentKind): Promise<string | null | undefined> {
    try {
      const reply = await this.channel.request<{ lastSession: string | null }>({ type: "cleanupFolders", instanceId, agent });
      return reply.ok ? reply.lastSession : undefined;
    } catch {
      return undefined;
    }
  }

  async sessionOffer(config: SandboxConfig, mode: StartMode, open: OpenTab[]): Promise<SessionOfferReply> {
    const reply = await this.channel.request<SessionOfferReply>({ type: "sessionOffer", config, mode, open });
    if (!reply.ok) throw new Error(reply.error);
    return reply;
  }

  setConsent(agent: AgentKind, track: boolean): void {
    this.channel.request({ type: "setConsent", agent, track }).catch(() => {});
  }

  dismissOlderHole(): void {
    this.channel.request({ type: "dismissOlderHole" }).catch(() => {});
  }

  /** *I have updated*: what a new probe found. */
  async recheckHole(): Promise<string> {
    try {
      const reply = await this.channel.request<{ supported: boolean; text: string }>({ type: "recheckHole" });
      return reply.ok ? reply.text : reply.error;
    } catch (e) {
      return `Hole could not be checked: ${String(e)}`;
    }
  }

  sweepFolders(): void {
    this.channel.request({ type: "sweepFolders" }).catch(() => {});
  }

  async pathStates(paths: string[]): Promise<(string | null)[]> {
    if (!paths.length) return [];
    const reply = await this.channel.request<{ states: (string | null)[] }>({ type: "pathStates", paths });
    return reply.ok ? reply.states : paths.map(() => null);
  }

  /** `hole modify` of a sandbox: the entries, the blocked names, or Hole's failure. */
  async modify(
    operation: "list" | "listBlocked" | "add" | "remove",
    projectDirectory: string,
    instanceId: string,
    setting: NetworkSetting,
    values: string[] = [],
  ): Promise<ModifyReply> {
    try {
      const reply = await this.channel.request<ModifyReply>({ type: "modify", operation, projectDirectory, instanceId, setting, values });
      return reply.ok ? reply : { failure: { failure: "other", message: reply.error } };
    } catch (e) {
      return { failure: { failure: "other", message: String(e) } };
    }
  }

  async networkFiles(projectDirectory: string, setting: NetworkSetting, agentSpec?: string): Promise<NetworkFiles | undefined> {
    const reply = await this.channel.request<NetworkFiles>({ type: "networkFiles", projectDirectory, setting, agentSpec });
    return reply.ok ? reply : undefined;
  }

  /** Adds entries to or removes them from a settings file; the reason when it failed. */
  async editEntries(
    scope: Scope,
    projectDirectory: string,
    setting: NetworkSetting,
    values: string[],
    remove: boolean,
  ): Promise<string | undefined> {
    try {
      const reply = await this.channel.request({ type: "editEntries", scope, projectDirectory, setting, values, remove });
      return reply.ok ? undefined : reply.error;
    } catch (e) {
      return String(e);
    }
  }

  async libraryFiles(projectDirectory: string, agentSpec?: string): Promise<LibraryFiles | undefined> {
    const reply = await this.channel.request<LibraryFiles>({ type: "libraryFiles", projectDirectory, agentSpec });
    return reply.ok ? reply : undefined;
  }

  /** Adds, changes or removes a library of a settings file; the reason when it failed. */
  async editLibrary(
    scope: Scope,
    projectDirectory: string,
    edit: "add" | "change" | "remove",
    hostPath: string,
    mountPath = "",
    readWrite = false,
  ): Promise<string | undefined> {
    try {
      const reply = await this.channel.request({ type: "editLibrary", scope, projectDirectory, edit, hostPath, mountPath, readWrite });
      return reply.ok ? undefined : reply.error;
    } catch (e) {
      return String(e);
    }
  }

  async offerRestartOnClose(dialog: DialogId, instanceId: string | null): Promise<void> {
    await this.channel.request({ type: "offerRestartOnClose", dialog, instanceId });
  }

  async pageState(key: string): Promise<unknown> {
    const reply = await this.channel.request<{ state: unknown }>({ type: "pageState", key });
    return reply.ok ? reply.state : null;
  }

  async savePageState(key: string, value: unknown): Promise<void> {
    await this.channel.request({ type: "savePageState", key, value });
  }

  /** Sends a note to the tab of `instanceId` in the tool window `origin`; false (after telling the user) when it did not get through. */
  async sendNote(origin: string, instanceId: string, references: NoteReference[], note: string): Promise<boolean> {
    try {
      const reply = await this.channel.request({ type: "sendNote", origin, instanceId, references, note });
      if (reply.ok) return true;
      this.notify("error", "Note not sent", reply.error);
    } catch (e) {
      console.error(e);
      // a late answer may still deliver it: the user should look before sending again
      this.notify("warning", "Note not confirmed", "The plugin did not answer in time; check the sandbox before sending again.");
    }
    return false;
  }

  async copy(text: string): Promise<boolean> {
    try {
      return (await this.channel.request({ type: "copy", text })).ok;
    } catch {
      return false;
    }
  }
}
