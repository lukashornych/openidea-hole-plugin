/** The Network dialog's rows and suggestions, free of the DOM. */
import type { BlockedName, NetworkEntry, Scope } from "../protocol";

/** One effective entry with the settings files that hold it at the top level. */
export interface EntryRow {
  entry: NetworkEntry;
  /** The files whose top-level setting holds it, global first. */
  savedIn: Scope[];
  /** In force from the settings, but removed from the files in this sandbox: the gateway keeps it until a restart. */
  removed: boolean;
  /** `profile '<name>'` when it is in the profile's merged settings but in neither file's top level. */
  profile?: string;
}

/** *Saved in* of an entry removed from the settings files that is in force until a restart. */
export const REMOVED = "removed — restart to apply";

export function entryRows(
  entries: NetworkEntry[],
  saved: Record<Scope, string[]>,
  removed: string[] = [],
  profileEntries: string[] = [],
  profile?: string,
): EntryRow[] {
  return entries.map((entry) => {
    const savedIn = (["global", "project"] as const).filter((scope) => saved[scope].includes(entry.entry));
    const runtime = entry.source === "runtime";
    const pending = !runtime && !savedIn.length && removed.includes(entry.entry);
    const fromProfile = profile !== undefined && !runtime && !savedIn.length && !pending && profileEntries.includes(entry.entry);
    return { entry, savedIn, removed: pending, profile: fromProfile ? profile : undefined };
  });
}

/** Remove can take it away: a runtime entry, or one in a settings file. */
export function removable(row: EntryRow): boolean {
  return row.entry.source === "runtime" || row.savedIn.length > 0;
}

/** The gateway keeps it until a restart after it left the settings files. */
export function needsRestart(row: EntryRow): boolean {
  return row.entry.source !== "runtime" && row.savedIn.length > 0;
}

export function savedInText(row: EntryRow): string {
  if (row.removed) return REMOVED;
  if (row.profile) return row.profile;
  return row.savedIn.join(", ");
}

/** What the dialog says about a selected entry that cannot be removed. */
export function explanation(row: EntryRow): string | undefined {
  if (row.removed) return "Removed from the settings files — in force until the sandbox restarts";
  if (row.profile) return `From the ${row.profile} (or a profile it extends) — edit the settings file`;
  if (row.entry.source.startsWith("agent:")) return "From an agent — cannot be removed";
  if (row.entry.source === "settings" && !row.savedIn.length) {
    return "From settings, but not in the top level of either file (a profile?) — edit the file";
  }
  if (row.entry.source === "settings") {
    return "From settings — Remove edits the settings file; closing this window offers a restart to apply it";
  }
  return undefined;
}

const WEB_PORTS = ":443,80";

/** The entry Allow suggests for a blocked name. */
export function allow(name: string): string {
  return name + WEB_PORTS;
}

/** The entry Allow on Ports… suggests: the user types the ports. */
export function allowOnPorts(name: string): string {
  return `${name}:`;
}

/** `*.<parent>:443,80`, only when the parent has at least two dots (Hole's `WildcardFor`). */
export function wildcard(name: string): string | undefined {
  const dot = name.indexOf(".");
  if (dot < 0) return undefined;
  const parent = name.slice(dot + 1);
  return (parent.match(/\./g)?.length ?? 0) >= 2 ? `*.${parent}${WEB_PORTS}` : undefined;
}

/** A blocked name's time as local time, `yyyy-MM-dd HH:mm:ss`; empty when unknown. */
export function localTime(time: string | null): string {
  if (!time) return "";
  const date = new Date(time);
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/** The entries an Add input holds: separated by whitespace. */
export function splitEntries(text: string): string[] {
  return text.split(/\s+/).filter(Boolean);
}

/** The message for a failed `hole modify`, by Hole's exit code. */
export function failureText(failure: { failure: string; message: string }): string {
  switch (failure.failure) {
    case "notRunning":
      return "The sandbox is not running or still starting.";
    case "olderHole":
      return "The sandbox was started by an older Hole; restart it to change its network.";
    case "applyFailed":
      return `The gateway did not apply the change; the previous allow list is still in force. ${failure.message}`;
    default:
      return failure.message;
  }
}

export type { BlockedName };
