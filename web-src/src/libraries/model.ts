/** The Libraries dialog's rows, free of the DOM. */
import type { Library, LibraryFiles, Scope, SettingsLibrary } from "../protocol";

export type RowSource = "global" | "project" | "projectOverridesGlobal" | "thisStart" | "profile" | "removed";

export interface LibraryRow {
  hostPath: string;
  mountPath: string;
  readWrite: boolean;
  /** `false` for a value that is not a string or an object with a `path`. */
  valid: boolean;
  source: RowSource;
  /** The profile's name for `profile` rows. */
  profile?: string;
  /** Differs from what the sandbox started with: applies on the next start. */
  restartToApply: boolean;
  /**
   * Another row names the same directory: a `--library` value of this start wins over the files; between two
   * file keys Hole mounts only one of them.
   */
  warning?: string;
}

/** What the files held when the dialog first opened for the instance: key → `mount|rw`. */
export type Snapshot = Record<string, string>;

function signature(library: SettingsLibrary): string {
  return `${library.mountPath}|${library.readWrite}|${library.origin}`;
}

/** The snapshot of the files' libraries, taken only while both files could be read. */
export function snapshotOf(files: LibraryFiles): Snapshot | undefined {
  if (files.global.problem || files.project.problem) return undefined;
  return Object.fromEntries(files.merged.map((l) => [l.hostPath, signature(l)]));
}

export function sourceText(row: LibraryRow): string {
  const text: Record<RowSource, string> = {
    global: "global",
    project: "project",
    projectOverridesGlobal: "project (overrides global)",
    thisStart: "this start",
    profile: `profile '${row.profile ?? ""}'`,
    removed: "removed — restart to apply",
  };
  return row.restartToApply && row.source !== "removed" ? `${text[row.source]} — restart to apply` : text[row.source];
}

/**
 * Resolves a host path roughly as Hole does to find duplicates: `~` against the home, a relative path in the
 * project directory, normalised; `$VAR` is compared as written.
 */
export function resolveHost(path: string, home: string | null, projectDirectory: string): string {
  let p = path.trim();
  while (p.length > 1 && p.endsWith("/")) p = p.slice(0, -1);
  let absolute: string;
  if (p === "~" && home) absolute = home;
  else if (p.startsWith("~/") && home) absolute = `${home}/${p.slice(2)}`;
  else if (!p) absolute = projectDirectory;
  // `$VAR` is expanded by Hole from its environment: compared as written
  else if (p.startsWith("$")) return p;
  else if (!p.startsWith("/") && !p.startsWith("~")) absolute = `${projectDirectory}/${p}`;
  else absolute = p;
  const parts: string[] = [];
  for (const part of absolute.split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") parts.pop();
    else parts.push(part);
  }
  return absolute.startsWith("/") ? `/${parts.join("/")}` : parts.join("/");
}

/**
 * The rows: the files' libraries (merged as Hole merges them), the `--library` values of this start, the
 * profile's libraries in neither file, and libraries that left the files since the snapshot.
 */
export function libraryRows(
  files: LibraryFiles,
  startLibraries: Library[],
  projectDirectory: string,
  profile: string | undefined,
  snapshot: Snapshot | undefined,
): LibraryRow[] {
  const rows: LibraryRow[] = files.merged.map((l) => ({
    hostPath: l.hostPath,
    mountPath: l.mountPath,
    readWrite: l.readWrite,
    valid: l.valid,
    source: l.origin,
    restartToApply: snapshot !== undefined && snapshot[l.hostPath] !== signature(l),
  }));
  for (const library of startLibraries) {
    const value = library.path.trim();
    if (!value) continue;
    // `--library PATH[:MOUNT]`: without a mount path it is mounted at its host path
    const [host, mount] = value.includes(":") ? [value.slice(0, value.indexOf(":")), value.slice(value.indexOf(":") + 1)] : [value, value];
    rows.push({ hostPath: host, mountPath: mount || host, readWrite: library.readWrite, valid: true, source: "thisStart", restartToApply: false });
  }
  for (const library of profile === undefined ? [] : files.profile) {
    rows.push({ ...library, valid: true, source: "profile", profile, restartToApply: false });
  }
  if (snapshot) {
    for (const key of Object.keys(snapshot)) {
      if (files.merged.some((l) => l.hostPath === key)) continue;
      const [mount, readWrite] = snapshot[key].split("|");
      rows.push({ hostPath: key, mountPath: mount, readWrite: readWrite === "true", valid: true, source: "removed", restartToApply: true });
    }
  }
  const resolved = rows.map((row) => resolveHost(row.hostPath, files.home, projectDirectory));
  rows.forEach((row, i) => {
    if (row.source === "removed" || row.source === "thisStart") return;
    const same = rows.filter((r, j) => j !== i && r.source !== "removed" && resolved[j] === resolved[i]);
    if (same.some((r) => r.source === "thisStart")) {
      row.warning = "Given with --library for this start, which wins over the settings";
    } else if (same.length) {
      const others = same.map((r) => `${r.hostPath} (${sourceText({ ...r, restartToApply: false })})`).join(", ");
      row.warning = `Same directory as ${others} — Hole mounts only one of them`;
    }
  });
  return rows;
}

/** The file a row edits: a `project (overrides global)` row edits the project file. */
export function scopeOf(row: LibraryRow): Scope | undefined {
  switch (row.source) {
    case "global":
      return "global";
    case "project":
    case "projectOverridesGlobal":
      return "project";
    default:
      return undefined;
  }
}

/** Why a mount path is not accepted (`SettingsLibraries.mountPathProblem`), undefined when it is. */
export function mountPathProblem(mountPath: string): string | undefined {
  const value = mountPath.trim();
  if (!value) return "Enter the path inside the sandbox";
  if (!value.startsWith("/") && value !== "~" && !value.startsWith("~/") && !value.startsWith("$")) {
    return "The mount path must be absolute (/libs/lib), in the sandbox home (~/lib) or start with a variable ($HOME/lib)";
  }
  return undefined;
}

/** The question before a removal. */
export function removeQuestion(row: LibraryRow): string {
  const scope = scopeOf(row);
  if (scope === "global") return `Remove ${row.hostPath} from the global settings file? This affects every project.`;
  const override = row.source === "projectOverridesGlobal" ? " The global entry for it applies again." : "";
  return `Remove ${row.hostPath} from the project settings file? The next start asks you to trust the project's settings again.${override}`;
}
