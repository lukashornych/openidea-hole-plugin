/**
 * Starting a favourite: at its stored project path at once, or after choosing the location in the location
 * popup. A stored path that is not a directory any more opens the popup with a warning.
 */
import type { PluginClient } from "../host/client";
import type { StartMode } from "../protocol";
import type { Favourite } from "./model";

/** The state the location popup opens with. */
export interface LocationState {
  favourite: Favourite;
  mode: StartMode;
  /** The tool window to start in. */
  origin?: string;
}

/** The absolute form of a stored path to check it, undefined when it cannot be told here (`~`). */
export function absolutePath(stored: string, projectRoot: string | null): string | undefined {
  if (stored.startsWith("/")) return stored;
  if (stored.startsWith("~") || !projectRoot) return undefined;
  return stored === "." ? projectRoot : `${projectRoot}/${stored}`;
}

/**
 * Starts a favourite: true when the start was asked for, false when the request did not get through, or the state
 * of the location popup when the user has to choose where it starts.
 */
export async function startFavourite(
  client: Pick<PluginClient, "projectRoot" | "isDirectory" | "startSandbox" | "notify">,
  favourite: Favourite,
  mode: StartMode,
  origin?: string,
): Promise<boolean | LocationState> {
  const stored = favourite.projectPath.trim();
  if (stored) {
    // no git listing for a stored path
    const path = absolutePath(stored, await client.projectRoot());
    // a folder the plugin may not look at is tried: Hole reports a missing one
    const directory = path ? await client.isDirectory(path) : undefined;
    if (directory !== false) {
      return client.startSandbox({ ...favourite.config, projectPath: stored }, mode, origin);
    }
    client.notify(
      "warning",
      "Project path not found",
      `The project path '${stored}' of favourite '${favourite.name}' does not exist; choose where to start.`,
    );
  }
  return { favourite, mode, origin };
}
