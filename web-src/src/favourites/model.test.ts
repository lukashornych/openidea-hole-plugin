import { describe, expect, it } from "vitest";
import { defaultConfig } from "../protocol";
import { validate } from "./form";
import {
  type Favourite,
  RECENT_LIMIT,
  addedFolder,
  cleanFolders,
  emptyState,
  favouriteOf,
  filterLocations,
  fromStored,
  removedFolder,
  startLocations,
  toStored,
} from "./model";

function favourite(name: string, scope: Favourite["scope"], agent = "claude"): Favourite {
  return { name, scope, config: { ...defaultConfig(), agent }, projectPath: "" };
}

describe("favourites", () => {
  it("round-trips through storage and gives missing fields the defaults", () => {
    const stored = toStored(favouriteOf("Review", "global", { ...defaultConfig(), projectPath: " ../x ", rebuild: true }, true));
    expect(stored).toMatchObject({ name: "Review", projectPath: "../x", config: { projectPath: ".", rebuild: true } });
    expect(fromStored([stored], "global")[0]).toMatchObject({ name: "Review", scope: "global", projectPath: "../x" });
    const old = fromStored([{ name: "Old", config: { agent: "codex", libraries: [{ path: "/l" }] } }, "garbage"], "project");
    expect(old).toHaveLength(1);
    expect(old[0].config).toMatchObject({ agent: "codex", imagePaste: true, projectPath: ".", libraries: [{ path: "/l", readWrite: false }] });
    expect(fromStored({}, "project")).toEqual([]);
    expect(favouriteOf("x", "project", { ...defaultConfig(), projectPath: "/a" }, false).projectPath).toBe("");
  });

  it("lists at most five favourites on the empty state, project ones first", () => {
    const lines = emptyState({
      project: [favourite("p1", "project")],
      global: ["g1", "g2", "g3", "g4", "g5"].map((n) => favourite(n, "global", "codex")),
    });
    expect(lines.map((l) => l.kind)).toEqual([
      "title",
      "newSandbox",
      "hint",
      "header",
      "favourite",
      "header",
      "favourite",
      "favourite",
      "favourite",
      "favourite",
      "moreAndEdit",
    ]);
    expect(lines[6]).toMatchObject({ text: "g1", secondary: "codex" });
  });

  it("shows favourites as plain text with the reason when Hole cannot start", () => {
    const lines = emptyState({ project: [], global: [favourite("g", "global")] }, "Run `hole update`.");
    expect(lines.map((l) => l.kind)).toEqual(["title", "newSandbox", "gap", "header", "disabledFavourite", "capability", "editFavourites"]);
    expect(emptyState({ project: [], global: [] }).map((l) => l.kind)).toEqual(["title", "newSandbox", "editFavourites"]);
  });

  it("keeps ten recent folders, newest first, compared normalised", () => {
    let folders: string[] = [];
    for (let i = 0; i < 12; i++) folders = addedFolder(folders, `/work/f${i}`);
    expect(folders).toHaveLength(RECENT_LIMIT);
    expect(folders[0]).toBe("/work/f11");
    folders = addedFolder(folders, "/work/./f5/");
    expect(folders[0]).toBe("/work/f5");
    expect(folders.filter((f) => f === "/work/f5")).toHaveLength(1);
    expect(removedFolder(folders, "/work/f5/")).not.toContain("/work/f5");
    expect(addedFolder([], "relative")).toEqual([]);
    expect(cleanFolders(["/a", "/a/", 3, "rel", "/b"])).toEqual(["/a", "/b"]);
  });

  it("offers the project root, the other worktrees and the external folders", () => {
    const locations = startLocations(
      "/work/app",
      [
        { path: "/work/app", head: "a", branch: "main", bare: false, detached: false, locked: false, prunable: false },
        { path: "/work/app-wt/fix", head: "b", branch: "fix/x", bare: false, detached: false, locked: false, prunable: false },
        { path: "/work/app-wt/det", head: "c", branch: null, bare: false, detached: true, locked: false, prunable: false },
        { path: "/repo.git", head: null, branch: null, bare: true, detached: false, locked: false, prunable: false },
      ],
      ["/elsewhere/lib"],
    );
    expect(locations.map((l) => [l.kind, l.label, l.projectPath])).toEqual([
      ["projectRoot", "Project root", "."],
      ["worktree", "fix/x", "/work/app-wt/fix"],
      ["worktree", "det", "/work/app-wt/det"],
      ["openExternal", "Open External Folder…", ""],
      ["recentExternal", "lib", "/elsewhere/lib"],
    ]);
    expect(filterLocations(locations, "FIX").map((l) => l.label)).toEqual(["fix/x"]);
  });
});

describe("form validation", () => {
  it("checks names, the project path and libraries", () => {
    const config = { ...defaultConfig(), agent: "Bad", profile: "-x", projectPath: "~other" };
    expect(validate(config, undefined).map((p) => p.field)).toEqual(["agent", "profile", "projectPath"]);
    const checks = {
      projectPath: "/missing",
      projectDirectory: "/missing",
      projectDirectoryExists: false,
      globalSettings: null,
      projectSettings: null,
      missingLibraries: ["/nolib"],
      agents: [],
      profiles: [],
      dockerBySettings: false,
    };
    const problems = validate(
      { ...defaultConfig(), projectPath: "/missing", libraries: [{ path: " /nolib ", readWrite: false }] },
      checks,
    );
    expect(problems).toEqual([
      { field: "projectPath", index: -1, message: "Directory does not exist." },
      { field: "library", index: 0, message: "Path does not exist." },
    ]);
    // outdated checks skip the path check; an unknown directory is not an error
    expect(validate({ ...defaultConfig(), projectPath: "/other" }, checks)).toEqual([]);
    expect(validate({ ...defaultConfig(), projectPath: "/x" }, { ...checks, projectPath: "/x", projectDirectoryExists: null })).toEqual([]);
    expect(validate({ ...defaultConfig(), projectPath: "" }, undefined, true)).toEqual([]);
  });
});
