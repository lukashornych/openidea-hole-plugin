/**
 * Favourites: named, stored sandbox configurations, and the lists built from them (the empty state, the
 * favourites popup, the location popup, the recent external folders). Free of the DOM so it can be tested.
 */
import { type SandboxConfig, type Worktree, agentSpec, defaultConfig } from "../protocol";

export type FavouriteScope = "project" | "global";

/**
 * A favourite. Its `config.projectPath` is always `.`; where it starts is `projectPath`, or, when that is
 * empty, chosen at every start (the project root, a git worktree or an external folder).
 */
export interface Favourite {
  name: string;
  scope: FavouriteScope;
  config: SandboxConfig;
  /** As typed (relative to the IDE project root, absolute, or starting with `~`); empty: chosen at every start. */
  projectPath: string;
}

/** The favourites of the current project followed by those of all projects. */
export interface Favourites {
  project: Favourite[];
  global: Favourite[];
}

/**
 * Reads favourites as stored (or as an older version stored them): missing fields get the defaults of a
 * fresh New Sandbox dialog, values of another type are dropped.
 */
export function fromStored(value: unknown, scope: FavouriteScope): Favourite[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item): Favourite[] => {
    if (typeof item !== "object" || item === null) return [];
    const stored = item as Record<string, unknown>;
    const config: Record<string, unknown> =
      typeof stored.config === "object" && stored.config !== null ? (stored.config as Record<string, unknown>) : {};
    const defaults = defaultConfig();
    const clean: SandboxConfig = {
      agent: text(config.agent, defaults.agent),
      profile: text(config.profile, ""),
      projectPath: ".",
      withDocker: flag(config.withDocker, false),
      unrestrictedNetwork: flag(config.unrestrictedNetwork, false),
      trustProject: flag(config.trustProject, false),
      dumpNetworkAccess: flag(config.dumpNetworkAccess, false),
      rebuild: flag(config.rebuild, false),
      updateAgents: flag(config.updateAgents, false),
      imagePaste: flag(config.imagePaste, true),
      libraries: Array.isArray(config.libraries)
        ? (config.libraries as unknown[])
            .filter((l): l is Record<string, unknown> => typeof l === "object" && l !== null)
            .map((l) => ({ path: text(l.path, ""), readWrite: flag(l.readWrite, false) }))
        : [],
      agentArgs: text(config.agentArgs, ""),
    };
    return [{ name: text(stored.name, ""), scope, config: clean, projectPath: text(stored.projectPath, "").trim() }];
  });
}

/** What is stored for a favourite (the scope is the storage key). */
export function toStored(favourite: Favourite): object {
  return {
    name: favourite.name,
    config: { ...favourite.config, projectPath: "." },
    projectPath: favourite.projectPath.trim(),
  };
}

/** A favourite made from a form: its location goes to `projectPath` when stored, the config keeps `.`. */
export function favouriteOf(name: string, scope: FavouriteScope, config: SandboxConfig, storePath: boolean): Favourite {
  return {
    name,
    scope,
    config: { ...config, projectPath: "." },
    projectPath: storePath ? config.projectPath.trim() : "",
  };
}

/** Most favourites shown on the empty state. */
export const EMPTY_STATE_LIMIT = 5;

export type EmptyStateLine =
  | { kind: "title" | "newSandbox" | "gap" | "hint" | "editFavourites" | "moreAndEdit"; text: string }
  | { kind: "header"; text: string }
  | { kind: "favourite" | "disabledFavourite"; text: string; secondary: string; favourite: Favourite }
  | { kind: "capability"; text: string };

/**
 * The lines of the empty state: at most {@link EMPTY_STATE_LIMIT} favourites, project ones first; when Hole
 * cannot start, the favourites are plain text and the reason follows them.
 *
 * @param cannotStart the reason Hole cannot start, undefined when it can (or was not probed yet)
 */
export function emptyState(favourites: Favourites, cannotStart?: string): EmptyStateLine[] {
  const lines: EmptyStateLine[] = [
    { kind: "title", text: "No sandboxes are running" },
    { kind: "newSandbox", text: "New Sandbox…" },
  ];
  const ordered = [...favourites.project, ...favourites.global];
  if (!ordered.length) {
    if (cannotStart) lines.push({ kind: "capability", text: cannotStart });
    lines.push({ kind: "editFavourites", text: "Edit Favourites…" });
    return lines;
  }
  lines.push(cannotStart ? { kind: "gap", text: "" } : { kind: "hint", text: "Shift+click starts in Debug Shell" });
  let group: FavouriteScope | undefined;
  for (const favourite of ordered.slice(0, EMPTY_STATE_LIMIT)) {
    if (favourite.scope !== group) {
      group = favourite.scope;
      lines.push({ kind: "header", text: group === "project" ? "This project" : "All projects" });
    }
    lines.push({
      kind: cannotStart ? "disabledFavourite" : "favourite",
      text: favourite.name,
      secondary: agentSpec(favourite.config),
      favourite,
    });
  }
  if (cannotStart) lines.push({ kind: "capability", text: cannotStart });
  lines.push({ kind: ordered.length > EMPTY_STATE_LIMIT ? "moreAndEdit" : "editFavourites", text: "Edit Favourites…" });
  return lines;
}

/** The most recent external folders remembered. */
export const RECENT_LIMIT = 10;

/** The absolute, normalised form of a folder path; undefined when it is blank or relative. */
export function normalizeFolder(path: string): string | undefined {
  const value = path.trim();
  if (!value.startsWith("/")) return undefined;
  const parts: string[] = [];
  for (const part of value.split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") parts.pop();
    else parts.push(part);
  }
  return `/${parts.join("/")}`;
}

/** `folders` with `path` on top, without duplicates (compared normalised), at most {@link RECENT_LIMIT}. */
export function addedFolder(folders: string[], path: string): string[] {
  const added = normalizeFolder(path);
  if (!added) return [...folders];
  return [added, ...folders.filter((f) => normalizeFolder(f) !== added)].slice(0, RECENT_LIMIT);
}

export function removedFolder(folders: string[], path: string): string[] {
  const removed = normalizeFolder(path);
  return folders.filter((f) => normalizeFolder(f) !== removed);
}

/** The valid, normalised entries of a stored list. */
export function cleanFolders(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  const result: string[] = [];
  for (const item of value) {
    const folder = typeof item === "string" ? normalizeFolder(item) : undefined;
    if (folder && !result.includes(folder)) result.push(folder);
  }
  return result.slice(0, RECENT_LIMIT);
}

export type LocationKind = "projectRoot" | "worktree" | "openExternal" | "recentExternal";

/** A row of the location popup. */
export interface Location {
  kind: LocationKind;
  label: string;
  /** Grey text after the label. */
  secondary: string;
  /** Where the favourite starts (the project path of the command). */
  projectPath: string;
}

/**
 * Where a favourite can start, in the order of the location popup: the IDE project root first, then every
 * other non-bare worktree of the project (the one the root lies in is not listed again), then *Open External
 * Folder…* and the recent external folders. A worktree starts at its top level.
 */
export function startLocations(projectRoot: string, worktrees: Worktree[], recentFolders: string[]): Location[] {
  const locations: Location[] = [{ kind: "projectRoot", label: "Project root", secondary: projectRoot, projectPath: "." }];
  let own: Worktree | undefined;
  let ownDepth = -1;
  for (const worktree of worktrees) {
    const depth = worktree.path.split("/").filter(Boolean).length;
    if (!worktree.bare && within(projectRoot, worktree.path) && depth > ownDepth) {
      own = worktree;
      ownDepth = depth;
    }
  }
  for (const worktree of worktrees) {
    if (worktree.bare || worktree === own) continue;
    const label = worktree.branch ?? worktree.path.split("/").filter(Boolean).pop() ?? worktree.path;
    locations.push({ kind: "worktree", label, secondary: worktree.path, projectPath: worktree.path });
  }
  locations.push({ kind: "openExternal", label: "Open External Folder…", secondary: "", projectPath: "" });
  for (const folder of recentFolders) {
    const label = folder.split("/").filter(Boolean).pop() ?? folder;
    locations.push({ kind: "recentExternal", label, secondary: folder, projectPath: folder });
  }
  return locations;
}

function within(path: string, parent: string): boolean {
  const p = normalizeFolder(path) ?? path;
  const q = normalizeFolder(parent) ?? parent;
  return q === "/" || p === q || p.startsWith(`${q}/`);
}

/** Rows whose label or path contains the typed text, case ignored (the popup's speed search). */
export function filterLocations(locations: Location[], query: string): Location[] {
  const q = query.trim().toLowerCase();
  if (!q) return locations;
  return locations.filter((l) => `${l.label} ${l.secondary}`.toLowerCase().includes(q));
}

function text(value: unknown, fallback: string): string {
  return typeof value === "string" ? value : fallback;
}

function flag(value: unknown, fallback: boolean): boolean {
  return typeof value === "boolean" ? value : fallback;
}
