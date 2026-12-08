import { describe, expect, it } from "vitest";
import { libraryRows, mountPathProblem, removeQuestion, resolveHost, snapshotOf, sourceText } from "../libraries/model";
import type { LibraryFiles } from "../protocol";
import {
  REMOVED,
  allow,
  allowOnPorts,
  entryRows,
  explanation,
  failureText,
  needsRestart,
  removable,
  savedInText,
  splitEntries,
  wildcard,
} from "./model";

describe("network rows", () => {
  const entries = [
    { entry: "api.example.com:443", source: "settings" },
    { entry: "registry.example.org:443,80", source: "agent:claude" },
    { entry: "*.cdn.example.net:443", source: "runtime" },
    { entry: "old.example.com:80,443", source: "settings" },
    { entry: "work.example.com:80,443", source: "settings" },
  ];

  it("say where an entry is saved and whether it can be removed", () => {
    const rows = entryRows(
      entries,
      { global: ["api.example.com:443"], project: ["api.example.com:443", "*.cdn.example.net:443"] },
      ["old.example.com:80,443"],
      ["work.example.com:80,443"],
      "profile 'work'",
    );
    expect(rows.map(savedInText)).toEqual(["global, project", "", "project", REMOVED, "profile 'work'"]);
    expect(rows.map(removable)).toEqual([true, false, true, false, false]);
    expect(rows.map(needsRestart)).toEqual([true, false, false, false, false]);
    expect(explanation(rows[1])).toBe("From an agent — cannot be removed");
    expect(explanation(rows[3])).toBe("Removed from the settings files — in force until the sandbox restarts");
    expect(explanation(rows[4])).toBe("From the profile 'work' (or a profile it extends) — edit the settings file");
    expect(
      explanation(entryRows([{ entry: "x.example.com:80,443", source: "settings" }], { global: [], project: [] })[0]),
    ).toBe("From settings, but not in the top level of either file (a profile?) — edit the file");
  });

  it("suggest entries for a blocked name", () => {
    expect(allow("telemetry.example.com")).toBe("telemetry.example.com:443,80");
    expect(allowOnPorts("db.example.com")).toBe("db.example.com:");
    expect(wildcard("cdn.a.b.example.org")).toBe("*.a.b.example.org:443,80");
    expect(wildcard("a.example.com")).toBeUndefined();
    expect(wildcard("localhost")).toBeUndefined();
    expect(splitEntries("  a.example.com   b.example.com:5432 ")).toEqual(["a.example.com", "b.example.com:5432"]);
    expect(failureText({ failure: "notRunning", message: "x" })).toBe("The sandbox is not running or still starting.");
    expect(failureText({ failure: "invalid", message: "bad value" })).toBe("bad value");
  });
});

describe("library rows", () => {
  const files: LibraryFiles = {
    global: { path: "/home/user/.hole/settings.json", exists: true, problem: null, notWritable: null },
    project: { path: "/work/app/.hole/settings.json", exists: true, problem: null, notWritable: null },
    merged: [
      { hostPath: "~/lib", mountPath: "/libs/lib", readWrite: false, valid: true, origin: "global" },
      { hostPath: "/home/user/lib", mountPath: "/libs/lib2", readWrite: true, valid: true, origin: "project" },
      { hostPath: "~/bad", mountPath: "", readWrite: false, valid: false, origin: "projectOverridesGlobal" },
    ],
    profile: [{ hostPath: "/opt/p", mountPath: "/p", readWrite: false }],
    home: "/home/user",
  };

  it("list the files, this start and the profile, and mark duplicates", () => {
    const rows = libraryRows(files, [{ path: "/opt/x:/x", readWrite: true }, { path: " ", readWrite: false }], "/work/app", "work", undefined);
    expect(rows.map(sourceText)).toEqual(["global", "project", "project (overrides global)", "this start", "profile 'work'"]);
    expect(rows[0].warning).toBe("Same directory as /home/user/lib (project) — Hole mounts only one of them");
    expect(rows[3].warning).toBeUndefined();
    const sameAsStart = libraryRows(files, [{ path: "~/lib:/l", readWrite: false }], "/work/app", undefined, undefined);
    expect(sameAsStart[0].warning).toBe("Given with --library for this start, which wins over the settings");
    expect(sameAsStart[3].warning).toBeUndefined();
    expect(rows[3]).toMatchObject({ hostPath: "/opt/x", mountPath: "/x", readWrite: true });
  });

  it("mark what changed since the snapshot and what left the files", () => {
    const snapshot = snapshotOf(files)!;
    const changed: LibraryFiles = {
      ...files,
      merged: [{ ...files.merged[0], mountPath: "/libs/other" }, files.merged[2]],
    };
    const rows = libraryRows(changed, [], "/work/app", undefined, snapshot);
    expect(rows.map(sourceText)).toEqual([
      "global — restart to apply",
      "project (overrides global)",
      "removed — restart to apply",
    ]);
    expect(snapshotOf({ ...files, global: { ...files.global, problem: "not valid JSON" } })).toBeUndefined();
  });

  it("resolve host paths and check mount paths", () => {
    expect(resolveHost("~/lib/", "/home/user", "/work/app")).toBe("/home/user/lib");
    expect(resolveHost("vendor/../lib", "/home/user", "/work/app")).toBe("/work/app/lib");
    expect(resolveHost("$HOME/lib", "/home/user", "/work/app")).toBe("$HOME/lib");
    expect(mountPathProblem("libs")).toMatch(/^The mount path must be absolute/);
    expect(mountPathProblem("$HOME/x")).toBeUndefined();
    expect(removeQuestion({ ...libraryRows(files, [], "/w", undefined, undefined)[0] })).toBe(
      "Remove ~/lib from the global settings file? This affects every project.",
    );
    expect(removeQuestion(libraryRows(files, [], "/w", undefined, undefined)[2])).toMatch(/The global entry for it applies again\.$/);
  });
});
