/**
 * The location popup *Start '<name>' in*: the project root, the other git worktrees, Open External Folder…
 * and the recent external folders (each with an X to forget it). Typing filters the rows.
 */
import { useEffect, useState } from "preact/hooks";
import { type Location, addedFolder, filterLocations, removedFolder, startLocations } from "../favourites/model";
import type { LocationState } from "../favourites/start";
import { fromStored } from "../favourites/model";
import type { DialogProps } from "./page";

/** The state the popup was opened with, undefined when it is unusable. */
export function locationStateOf(state: unknown): LocationState | undefined {
  if (typeof state !== "object" || state === null) return undefined;
  const s = state as { favourite?: unknown; mode?: unknown };
  const favourite = fromStored([s.favourite], "project")[0];
  if (!favourite) return undefined;
  return {
    favourite,
    mode: s.mode === "debug" ? "debug" : "agent",
    origin: typeof (s as { origin?: unknown }).origin === "string" ? (s as { origin: string }).origin : undefined,
  };
}

export function LocationsPopup({ client, close }: DialogProps) {
  const [state, setState] = useState<LocationState>();
  const [root, setRoot] = useState("");
  const [locations, setLocations] = useState<Location[]>([]);
  const [folders, setFolders] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const [missing, setMissing] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void (async () => {
      const [opened, worktrees, recent] = await Promise.all([
        client.dialogState("locations"),
        client.worktrees(),
        client.recentFolders(),
      ]);
      const parsed = locationStateOf(opened);
      if (!parsed) {
        close();
        return;
      }
      setState(parsed);
      setRoot(worktrees.projectRoot ?? "");
      setFolders(recent);
      setLocations(startLocations(worktrees.projectRoot ?? "", worktrees.worktrees, recent));
      // folders the plugin may read are checked; others are tried, and Hole reports a missing one
      const states = await Promise.all(recent.map((folder) => client.isDirectory(folder).catch(() => undefined)));
      setMissing(recent.filter((_, i) => states[i] === false));
    })().catch((e) => console.error(e));
  }, [client]);

  if (!state) return <div class="popup" />;
  const { favourite, mode, origin } = state;

  const start = async (projectPath: string) => {
    if (await client.startSandbox({ ...favourite.config, projectPath }, mode, origin)) close();
  };
  const remember = async (path: string) => {
    const next = addedFolder(folders, path);
    setFolders(next);
    await client.saveRecentFolders(next);
  };
  const chooseOnce = async (location: Location) => {
    switch (location.kind) {
      case "projectRoot":
      case "worktree":
        await start(location.projectPath);
        return;
      case "openExternal": {
        // the popup closes while the chooser has the focus: the code picks, records and starts
        await client.startInPickedFolder(`Start '${favourite.name}' in Folder`, favourite.config, mode, origin);
        close();
        return;
      }
      case "recentExternal":
        if (missing.includes(location.projectPath)) {
          client.notify("error", "Hole sandbox not started", `The folder ${location.projectPath} no longer exists.`);
          return;
        }
        await remember(location.projectPath);
        await start(location.projectPath);
    }
  };
  const choose = async (location: Location) => {
    if (busy) return;
    setBusy(true);
    try {
      await chooseOnce(location);
    } finally {
      setBusy(false);
    }
  };
  const forget = async (location: Location) => {
    const next = removedFolder(folders, location.projectPath);
    setFolders(next);
    setLocations(locations.filter((l) => l !== location));
    await client.saveRecentFolders(next);
  };

  const shown = filterLocations(locations, query);
  return (
    <div class="popup">
      <p class="dialog-title">Start '{favourite.name}' in</p>
      <input
        class="search"
        autoFocus
        value={query}
        placeholder="Type to filter"
        onInput={(e) => setQuery(e.currentTarget.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && shown[0]) {
            e.preventDefault();
            void choose(shown[0]);
          }
        }}
      />
      {shown.map((location, index) => (
        <div key={`${location.kind}-${location.projectPath}-${index}`}>
          {location.kind === "worktree" && shown[index - 1]?.kind !== "worktree" && <p class="group">Worktrees</p>}
          {location.kind === "openExternal" && <p class="group">External</p>}
          <span class="row list-row-wrap">
            <button type="button" class="list-row" onClick={() => void choose(location)}>
              {location.kind === "openExternal" ? "📁 " : ""}
              {location.label}{" "}
              <span class="dim">
                {location.kind === "projectRoot" ? root : location.secondary}
                {missing.includes(location.projectPath) ? " (not found)" : ""}
              </span>
            </button>
            {location.kind === "recentExternal" && (
              <button type="button" class="icon" title="Remove from Recent Folders" onClick={() => void forget(location)}>
                ×
              </button>
            )}
          </span>
        </div>
      ))}
      {mode === "debug" && <p class="hint">Debug Shell</p>}
    </div>
  );
}
