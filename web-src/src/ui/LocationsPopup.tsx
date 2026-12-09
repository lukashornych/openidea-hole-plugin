/**
 * The location popup *Start '<name>' in*: the project root, the other git worktrees, Open External Folder…
 * and the recent external folders (each with an X to forget it). Typing filters the rows.
 */
import { useEffect, useState } from "preact/hooks";
import { type Location, addedFolder, filterLocations, removedFolder, startLocations } from "../favourites/model";
import type { LocationState } from "../favourites/start";
import type { Level, SandboxConfig, StartMode, WorktreesReply } from "../protocol";
import { Icon } from "./icons";
import { type Anchor, type ListItem, ListPopup } from "./ListPopup";

/** What the popup asks of the code. */
export interface LocationServices {
  worktrees(): Promise<WorktreesReply>;
  recentFolders(): Promise<string[]>;
  saveRecentFolders(folders: string[]): Promise<void>;
  isDirectory(path: string): Promise<boolean | undefined>;
  startSandbox(config: SandboxConfig, mode: StartMode, origin?: string): Promise<boolean>;
  startInPickedFolder(title: string, config: SandboxConfig, mode: StartMode, origin?: string): Promise<string | undefined>;
  notify(level: Level, title: string, body: string): void;
}

export function LocationsPopup(props: {
  state: LocationState;
  services: LocationServices;
  anchor?: Anchor;
  onClose(blurred?: boolean): void;
}) {
  const { state, services } = props;
  const { favourite, mode, origin } = state;
  const [root, setRoot] = useState("");
  const [locations, setLocations] = useState<Location[]>();
  const [folders, setFolders] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const [missing, setMissing] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void (async () => {
      const [worktrees, recent] = await Promise.all([services.worktrees(), services.recentFolders()]);
      setRoot(worktrees.projectRoot ?? "");
      setFolders(recent);
      setLocations(startLocations(worktrees.projectRoot ?? "", worktrees.worktrees, recent));
      // folders the plugin may read are checked; others are tried, and Hole reports a missing one
      const states = await Promise.all(recent.map((folder) => services.isDirectory(folder).catch(() => undefined)));
      setMissing(recent.filter((_, i) => states[i] === false));
    })().catch((e) => console.error(e));
  }, [services]);

  const start = async (projectPath: string) => {
    if (await services.startSandbox({ ...favourite.config, projectPath }, mode, origin)) props.onClose();
  };
  const remember = async (path: string) => {
    const next = addedFolder(folders, path);
    setFolders(next);
    await services.saveRecentFolders(next);
  };
  const chooseOnce = async (location: Location) => {
    switch (location.kind) {
      case "projectRoot":
      case "worktree":
        await start(location.projectPath);
        return;
      case "openExternal": {
        // the popup closes while the chooser has the focus: the code picks, records and starts
        props.onClose();
        await services.startInPickedFolder(`Start '${favourite.name}' in Folder`, favourite.config, mode, origin);
        return;
      }
      case "recentExternal":
        if (missing.includes(location.projectPath)) {
          services.notify("error", "Hole sandbox not started", `The folder ${location.projectPath} no longer exists.`);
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
    setLocations(locations?.filter((l) => l !== location));
    await services.saveRecentFolders(next);
  };

  const shown = filterLocations(locations ?? [], query);
  const items: ListItem[] = [];
  shown.forEach((location, index) => {
    if (location.kind === "worktree" && shown[index - 1]?.kind !== "worktree") {
      items.push({ kind: "section", key: "s-worktrees", label: "Worktrees" });
    }
    const external = (l?: Location) => l?.kind === "openExternal" || l?.kind === "recentExternal";
    if (external(location) && !external(shown[index - 1])) {
      items.push({ kind: "section", key: "s-external", label: "External" });
    }
    const gone = missing.includes(location.projectPath);
    items.push({
      kind: "row",
      key: `${location.kind}-${location.projectPath}-${index}`,
      label: location.label,
      detail: `${location.kind === "projectRoot" ? root : location.secondary}${gone ? " (not found)" : ""}`,
      icon: "folder",
      choose: () => void choose(location),
      end:
        location.kind === "recentExternal" ? (
          <button
            type="button"
            class="k-ib small"
            title="Remove from Recent Folders"
            aria-label="Remove from Recent Folders"
            onClick={(e) => {
              e.stopPropagation();
              void forget(location);
            }}
          >
            <Icon name="close" />
          </button>
        ) : undefined,
    });
  });

  return (
    <ListPopup
      title={`Start '${favourite.name}' in`}
      placeholder="Filter"
      query={query}
      onQuery={setQuery}
      items={items}
      empty={locations ? "Nothing matches" : "Loading…"}
      footer={mode === "debug" ? "Debug Shell" : undefined}
      anchor={props.anchor}
      width={480}
      onClose={props.onClose}
    />
  );
}
