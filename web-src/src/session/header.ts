/** What the sandbox header shows, derived from a tab without the DOM so it can be tested. */
import type { Checkout } from "../protocol";
import type { TabView } from "./manager";
import { projectFolder } from "./presentation";
import { type StagedChanges, effectiveDocker, effectiveUnrestricted, isEmpty } from "./staged";

export interface HeaderModel {
  debug: boolean;
  /** Hole has not reported the instance yet: skeleton placeholders. */
  pending: boolean;
  /** The metadata fields are known. */
  metadata: boolean;
  /** Docker-in-Docker shown: the staged value, otherwise Hole's. */
  docker: boolean;
  dockerStaged: boolean;
  /** A click on the Docker pill stages Docker-in-Docker toggled (only while running). */
  dockerToggle: boolean;
  unrestricted: boolean;
  unrestrictedStaged: boolean;
  networkToggle: boolean;
  /** The sandbox uses a global settings file (a `global(<path>)` label). */
  globalUsed: boolean;
  /** The sandbox uses a project settings file (`project` or `project(<path>)`). */
  projectUsed: boolean;
  /** The settings labels as in `hole list`, e.g. `global(~/.hole/settings.json)+project`, or `none`. */
  settingsLabel: string;
  /** `main`, `app-worktrees/fix (worktree)`, `tools/lib (external)`, … or the folder name. */
  project: string;
  projectPath: string;
  /** "Restarting for N s" while a restart is prepared. */
  restarting?: string;
  restart: boolean;
  network: boolean;
  libraries: boolean;
  /** "Exited with code N" (or "Exited") unless the sandbox runs. */
  exited?: string;
  /** Apply is offered: changes are staged and the sandbox runs (with metadata) or has exited. */
  apply: boolean;
}

export function headerModel(tab: TabView, checkout: Checkout, staged: StagedChanges, now: number): HeaderModel {
  const info = tab.info;
  const alive = tab.state !== "exited";
  const running = tab.state === "running";
  const exited = tab.state === "exited" && tab.restartingSince === undefined;
  const runningDocker = info?.docker ?? false;
  const runningUnrestricted = info?.flags.unrestricted ?? false;
  const known = info !== undefined;
  return {
    debug: tab.mode === "debug",
    pending: !known && alive,
    metadata: known,
    docker: known && effectiveDocker(staged, runningDocker),
    dockerStaged: known && effectiveDocker(staged, runningDocker) !== runningDocker,
    dockerToggle: running && known,
    unrestricted: known && effectiveUnrestricted(staged, runningUnrestricted),
    unrestrictedStaged: known && effectiveUnrestricted(staged, runningUnrestricted) !== runningUnrestricted,
    networkToggle: running && known,
    globalUsed: known && info.settings.some((label) => label.startsWith("global(")),
    projectUsed: known && info.settings.some((label) => label === "project" || label.startsWith("project(")),
    settingsLabel: known ? info.settings.join("+") || "none" : "",
    project: known ? projectLabel(info.projectPath, checkout) : "",
    projectPath: info?.projectPath ?? "",
    restarting:
      tab.restartingSince === undefined
        ? undefined
        : `Restarting for ${Math.max(0, Math.floor((now - tab.restartingSince) / 1000))} s`,
    restart: tab.restartingSince === undefined && (running || tab.state === "exited"),
    network: running,
    libraries: running,
    exited: exited ? (tab.exitCode === null || tab.exitCode === undefined ? "Exited" : `Exited with code ${tab.exitCode}`) : undefined,
    apply: !isEmpty(staged) && tab.restartingSince === undefined && ((running && known) || tab.state === "exited"),
  };
}

/**
 * The tooltip of a Network or Docker pill, undefined for a plain label.
 *
 * @param option    the option the pill shows, e.g. `Docker-in-Docker`
 * @param shown     the value the pill shows (the staged target when staged)
 * @param staged    the value is staged and not applied yet
 * @param clickable a click stages the toggled value
 */
export function pillTooltip(option: string, shown: boolean, staged: boolean, clickable: boolean): string | undefined {
  const onOff = (value: boolean) => (value ? "on" : "off");
  if (staged) {
    const text = `Not applied: the sandbox runs with ${option} ${onOff(!shown)}. Apply restarts it with ${option} ${onOff(shown)}.`;
    return clickable ? `${text} Click again to undo.` : text;
  }
  return clickable ? `Click to turn ${option} ${onOff(!shown)} (applies on restart)` : undefined;
}

/**
 * `main` for the main worktree of the IDE project's repository; any other checkout as its parent and project
 * folder with the checkout kind (`app-worktrees/fix (worktree)`); outside git the project folder name.
 */
export function projectLabel(projectPath: string, checkout: Checkout): string {
  if (!projectPath) return "";
  if (checkout === "main") return "main";
  const folder = projectFolder(projectPath);
  const parts = projectPath.split("/").filter(Boolean);
  const parent = parts.length >= 2 ? parts[parts.length - 2] : undefined;
  const label = checkout !== "none" && parent ? `${parent}/${folder}` : folder;
  switch (checkout) {
    case "worktree":
      return `${label} (worktree)`;
    case "external":
      return `${label} (external)`;
    case "externalWorktree":
      return `${label} (external worktree)`;
    default:
      return label;
  }
}
