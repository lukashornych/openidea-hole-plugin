import { describe, expect, it } from "vitest";
import { defaultConfig } from "../protocol";
import { headerModel, pillTooltip, projectLabel } from "./header";
import type { TabView } from "./manager";
import * as Staged from "./staged";
import { instance } from "./testing";

function tab(extra: Partial<TabView> = {}): TabView {
  return {
    id: "1",
    config: defaultConfig(),
    mode: "agent",
    state: "running",
    instanceId: "r8tq2c",
    agentTitle: "",
    projectDirectory: "/work/app",
    staged: Staged.NONE,
    checkout: "none",
    ...extra,
  };
}

describe("StagedChanges", () => {
  it("toggles to a change and back to nothing", () => {
    const docker = Staged.toggleDocker(Staged.NONE, false);
    expect(docker).toEqual({ docker: true, unrestricted: undefined });
    expect(Staged.isEmpty(Staged.toggleDocker(docker, false))).toBe(true);
    const both = Staged.toggleUnrestricted(docker, true);
    expect(Staged.changes(both)).toEqual(["unrestrictedOff", "dockerOn"]);
    expect(Staged.apply(both, defaultConfig())).toMatchObject({ withDocker: true, unrestrictedNetwork: false });
  });

  it("keeps only what a started configuration does not have", () => {
    const both: Staged.StagedChanges = { docker: true, unrestricted: true };
    expect(Staged.without(both, { ...defaultConfig(), withDocker: true })).toEqual({
      docker: undefined,
      unrestricted: true,
    });
  });
});

describe("headerModel", () => {
  it("shows skeletons until Hole reports the instance, then the pills", () => {
    expect(headerModel(tab({ state: "starting" }), "none", Staged.NONE, 0)).toMatchObject({
      pending: true,
      metadata: false,
      restart: false,
      network: false,
    });
    const info = instance("r8tq2c", "running", {
      docker: true,
      settings: ["global(~/.hole/settings.json)", "project(/x/p.json)"],
      projectPath: "/work/app",
    });
    expect(headerModel(tab({ info }), "main", Staged.NONE, 0)).toMatchObject({
      pending: false,
      docker: true,
      dockerToggle: true,
      unrestricted: false,
      globalUsed: true,
      projectUsed: true,
      settingsLabel: "global(~/.hole/settings.json)+project(/x/p.json)",
      project: "main",
      restart: true,
      network: true,
      apply: false,
    });
  });

  it("shows the staged target and offers Apply while running or exited", () => {
    const info = instance("r8tq2c", "running");
    const staged = Staged.toggleDocker(Staged.NONE, false);
    expect(headerModel(tab({ info }), "none", staged, 0)).toMatchObject({ docker: true, dockerStaged: true, apply: true });
    const exited = headerModel(tab({ info, state: "exited", exitCode: 2 }), "none", staged, 0);
    expect(exited).toMatchObject({ apply: true, dockerToggle: false, exited: "Exited with code 2", restart: true });
    expect(headerModel(tab({ info, state: "exited", exitCode: null }), "none", Staged.NONE, 0).exited).toBe("Exited");
    expect(
      headerModel(tab({ info, state: "running", restartingSince: 1_000 }), "none", staged, 4_500),
    ).toMatchObject({ restarting: "Restarting for 3 s", apply: false, restart: false });
    expect(headerModel(tab({ info: undefined }), "none", staged, 0).apply).toBe(false);
  });

  it("labels the checkout", () => {
    expect(projectLabel("/work/app", "main")).toBe("main");
    expect(projectLabel("/work/app-worktrees/fix", "worktree")).toBe("app-worktrees/fix (worktree)");
    expect(projectLabel("/work/tools/lib", "external")).toBe("tools/lib (external)");
    expect(projectLabel("/work/tools-worktrees/fix", "externalWorktree")).toBe("tools-worktrees/fix (external worktree)");
    expect(projectLabel("/work/app", "none")).toBe("app");
    expect(projectLabel("", "main")).toBe("");
  });

  it("explains the pills", () => {
    expect(pillTooltip("Docker-in-Docker", true, true, true)).toBe(
      "Not applied: the sandbox runs with Docker-in-Docker off. Apply restarts it with Docker-in-Docker on. Click again to undo.",
    );
    expect(pillTooltip("Docker-in-Docker", false, false, true)).toBe(
      "Click to turn Docker-in-Docker on (applies on restart)",
    );
    expect(pillTooltip("Docker-in-Docker", false, false, false)).toBeUndefined();
  });
});
