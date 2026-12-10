/** A selection or files sent to the agent of a sandbox: the text typed into the tab and the tabs that can take it. */
import { type NoteReference, agentSpec, isReferences } from "../protocol";
import type { TabView } from "./manager";
import { SessionManager } from "./manager";
import { cleanTitle } from "./presentation";

/** A tab the Send to Agent dialog offers (its state). */
export interface NoteTarget {
  instanceId: string;
  label: string;
  /** The directory a reference is made relative to; null when unknown. */
  projectDirectory: string | null;
}

/** What the Send to Agent dialog opens with. */
export interface NoteDialogState {
  origin: string;
  references: NoteReference[];
  /** Empty when no agent runs in the tool window: nothing can be sent. */
  targets: NoteTarget[];
  /** The preselected instance ID; empty without targets. */
  selected: string;
}

const BRACKETED_START = "\u001b[200~";
const BRACKETED_END = "\u001b[201~";

/**
 * Line breaks as LF, and no control characters but LF and TAB: an ESC would let the text end the bracketed paste
 * early, and what follows would arrive as keys.
 */
export function cleanText(text: string): string {
  return text.replace(/\r\n?/g, "\n").replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/g, "");
}

function trimSlashes(path: string): string {
  return path.length > 1 ? path.replace(/\/+$/, "") : path;
}

/**
 * An `@` mention as the IDE's own *Send to Agent* writes it: `@path:first-last` (one line: `@path:line`), or `@path`
 * of a file or folder; the path relative to `projectDirectory` when it is inside it (`./` for the folder itself).
 */
export function referenceText(reference: NoteReference, projectDirectory: string | null | undefined): string {
  let path = reference.file;
  const directory = projectDirectory ? trimSlashes(projectDirectory) : "";
  if (directory && path.startsWith(`${directory === "/" ? "" : directory}/`)) {
    path = path.slice(directory === "/" ? 1 : directory.length + 1) || "./";
  }
  path = `@${cleanText(path).replace(/\n/g, "")}`;
  const { firstLine, lastLine } = reference;
  if (firstLine === undefined || lastLine === undefined) return path;
  return `${path}:${firstLine === lastLine ? `${firstLine}` : `${firstLine}-${lastLine}`}`;
}

/** The references, one per line: a path cannot hold a line break. */
export function referencesText(references: NoteReference[], projectDirectory: string | null | undefined): string {
  return references.map((r) => referenceText(r, projectDirectory)).join("\n");
}

/** The references, then the note on the next lines (only the references when the note is empty). */
export function noteMessage(reference: string, note: string): string {
  const text = cleanText(note).replace(/\s+$/, "");
  return text ? `${reference}\n${text}` : reference;
}

/** The message as one bracketed paste: the agent takes it as typed text, line breaks included. */
export function bracketedNote(message: string): string {
  return `${BRACKETED_START}${message}${BRACKETED_END}`;
}

/** The tabs a note can go to: agents (not Debug Shells) whose program runs. */
export function runningAgentTabs(views: TabView[]): TabView[] {
  return views.filter((tab) => tab.mode === "agent" && tab.state === "running");
}

/** The directory a tab's references are relative to. */
export function projectDirectoryOf(tab: TabView): string | null {
  return tab.info?.projectPath ?? tab.projectDirectory ?? null;
}

/** `agent · title · ID — folder`, the title only once the agent set one. */
export function targetLabel(tab: TabView): string {
  const title = cleanTitle(tab.agentTitle);
  return `${agentSpec(tab.config)}${title ? ` · ${title}` : ""} · ${tab.instanceId} — ${SessionManager.folderOf(tab)}`;
}

export function noteTargets(views: TabView[]): NoteTarget[] {
  return runningAgentTabs(views).map((tab) => ({
    instanceId: tab.instanceId,
    label: targetLabel(tab),
    projectDirectory: projectDirectoryOf(tab),
  }));
}

/** The instance ID the dialog preselects: the selected tab when it can take the note, else the first that can. */
export function preselect(views: TabView[], selectedId: string | undefined): string | undefined {
  const running = runningAgentTabs(views);
  return (running.find((tab) => tab.id === selectedId) ?? running[0])?.instanceId;
}

/** The dialog state read leniently; undefined when it is not one. */
export function noteDialogState(value: unknown): NoteDialogState | undefined {
  if (typeof value !== "object" || value === null) return undefined;
  const state = value as Record<string, unknown>;
  if (typeof state.origin !== "string" || !isReferences(state.references) || !Array.isArray(state.targets)) {
    return undefined;
  }
  const targets = state.targets.filter(
    (t): t is NoteTarget =>
      typeof t === "object" &&
      t !== null &&
      typeof (t as NoteTarget).instanceId === "string" &&
      typeof (t as NoteTarget).label === "string",
  );
  const selected = typeof state.selected === "string" ? state.selected : (targets[0]?.instanceId ?? "");
  return {
    origin: state.origin,
    references: state.references,
    targets: targets.map((t) => ({ ...t, projectDirectory: typeof t.projectDirectory === "string" ? t.projectDirectory : null })),
    selected,
  };
}
