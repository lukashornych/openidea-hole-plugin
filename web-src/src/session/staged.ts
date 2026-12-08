/**
 * Options clicked on the Network and Docker pills of a sandbox header, waiting for the next restart of the
 * tab. An entry is only ever a change: toggling back to the value the sandbox runs with drops it.
 */
import type { SandboxConfig } from "../protocol";
import type { RestartChange } from "./presentation";

export interface StagedChanges {
  /** Docker-in-Docker the next start gets; undefined when not staged. */
  docker?: boolean;
  /** Unrestricted network the next start gets; undefined when not staged. */
  unrestricted?: boolean;
}

export const NONE: StagedChanges = {};

export function isEmpty(staged: StagedChanges): boolean {
  return staged.docker === undefined && staged.unrestricted === undefined;
}

/** The value the header shows: the staged one, or what the sandbox runs with. */
export function effectiveDocker(staged: StagedChanges, running: boolean): boolean {
  return staged.docker ?? running;
}

export function effectiveUnrestricted(staged: StagedChanges, running: boolean): boolean {
  return staged.unrestricted ?? running;
}

/** Toggles Docker-in-Docker; `running` is what Hole reports for the sandbox. */
export function toggleDocker(staged: StagedChanges, running: boolean): StagedChanges {
  const target = !effectiveDocker(staged, running);
  return { ...staged, docker: target === running ? undefined : target };
}

export function toggleUnrestricted(staged: StagedChanges, running: boolean): StagedChanges {
  const target = !effectiveUnrestricted(staged, running);
  return { ...staged, unrestricted: target === running ? undefined : target };
}

/** The staged changes in the order of the header pills: network first, then Docker. */
export function changes(staged: StagedChanges): RestartChange[] {
  const result: RestartChange[] = [];
  if (staged.unrestricted !== undefined) result.push(staged.unrestricted ? "unrestrictedOn" : "unrestrictedOff");
  if (staged.docker !== undefined) result.push(staged.docker ? "dockerOn" : "dockerOff");
  return result;
}

/** The configuration the next start uses. */
export function apply(staged: StagedChanges, config: SandboxConfig): SandboxConfig {
  return {
    ...config,
    withDocker: staged.docker ?? config.withDocker,
    unrestrictedNetwork: staged.unrestricted ?? config.unrestrictedNetwork,
  };
}

/**
 * Drops the entries a newly started configuration already has. A restart may be refused or retried, so the
 * staging is reconciled with what actually started instead of being cleared when the restart is asked for.
 */
export function without(staged: StagedChanges, started: SandboxConfig): StagedChanges {
  return {
    docker: staged.docker === started.withDocker ? undefined : staged.docker,
    unrestricted: staged.unrestricted === started.unrestrictedNetwork ? undefined : staged.unrestricted,
  };
}
