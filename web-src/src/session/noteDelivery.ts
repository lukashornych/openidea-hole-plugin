/**
 * The tool window's part of *Hole: Send Selection to Sandbox…* and *Send to Hole…*: it opens the Send to Agent dialog
 * with its agents and types the note into the chosen tab.
 */
import type { DialogId, Level, NoteReference } from "../protocol";
import type { TabView } from "./manager";
import {
  type NoteDialogState,
  bracketedNote,
  noteMessage,
  noteTargets,
  preselect,
  projectDirectoryOf,
  referencesText,
  runningAgentTabs,
} from "./note";

/** The pause between the paste and its Enter, so the agent takes the paste as a whole first. */
export const ENTER_DELAY_MS = 50;

export interface NoteDeliveryDeps {
  /** This tool window's token. */
  origin: string;
  views(): TabView[];
  selected(): string | undefined;
  select(tabId: string): void;
  input(tabId: string, data: string): void;
  /** Whether the tab's program asked for bracketed paste. */
  bracketedPaste(tabId: string): boolean;
  openDialog(dialog: DialogId, state: NoteDialogState): Promise<unknown>;
  /** The root of this window's project; null when unknown. */
  projectRoot(): Promise<string | null>;
  notify(level: Level, title: string, body: string): void;
}

const NOT_SENT = "Note not sent";

function trimSlashes(path: string): string {
  return path.length > 1 ? path.replace(/\/+$/, "") : path;
}

export class NoteDelivery {
  constructor(private readonly deps: NoteDeliveryDeps) {}

  /**
   * The intention or *Send to Hole…* was picked. The tool window of the project opens the dialog; without a project,
   * the tool window used last (`origin`, every one without it). With no agent running here the dialog has no sandbox
   * to choose.
   */
  async onNoteRequested(
    projectRoot: string | null | undefined,
    origin: string | null | undefined,
    references: NoteReference[],
  ): Promise<void> {
    if (projectRoot) {
      const own = await this.deps.projectRoot().catch(() => null);
      if (!own || trimSlashes(own) !== trimSlashes(projectRoot)) return;
    } else if (origin && origin !== this.deps.origin) {
      return;
    }
    const views = this.deps.views();
    const selected = preselect(views, this.deps.selected()) ?? "";
    void this.deps.openDialog("send-note", { origin: this.deps.origin, references, targets: noteTargets(views), selected });
  }

  /** Types the note into the running agent tab of `instanceId` and presses Enter. */
  async deliver(origin: string, instanceId: string, references: NoteReference[], note: string): Promise<void> {
    if (origin !== this.deps.origin) return;
    const tab = runningAgentTabs(this.deps.views()).find((t) => t.instanceId === instanceId);
    if (!tab) {
      this.deps.notify("warning", NOT_SENT, `The sandbox ${instanceId} is no longer running.`);
      return;
    }
    if (!this.deps.bracketedPaste(tab.id)) {
      this.deps.notify("warning", NOT_SENT, `The agent in ${instanceId} is not ready for input.`);
      return;
    }
    this.deps.input(tab.id, bracketedNote(noteMessage(referencesText(references, projectDirectoryOf(tab)), note)));
    this.deps.select(tab.id);
    await new Promise((resolve) => setTimeout(resolve, ENTER_DELAY_MS));
    // the Enter goes only to the program the paste went to
    const now = this.deps.views().find((t) => t.id === tab.id);
    if (now?.instanceId === tab.instanceId && now.state === "running") this.deps.input(tab.id, "\r");
  }
}
