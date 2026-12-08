/** Texts of a sandbox tab, free of the DOM so they can be tested. */
import { type SandboxConfig, agentSpec } from "../protocol";

/** Separator between the agent and the title. */
export const SEPARATOR = " · ";
/** Longest agent title shown in a tab; longer ones are shortened with an ellipsis. */
export const MAX_TITLE_LENGTH = 60;

/**
 * The tab title `agent[:profile] · title`: the title the agent set through OSC 0/2, or the project folder
 * name until it sets one.
 */
export function tabTitle(config: SandboxConfig, agentTitle: string, projectFolder: string): string {
  const title = cleanTitle(agentTitle);
  return agentSpec(config) + SEPARATOR + (title || projectFolder);
}

/** Removes control characters, collapses whitespace and shortens a terminal title. */
export function cleanTitle(title: string): string {
  const clean = title.replace(/[\u0000-\u001f\u007f]/g, " ").replace(/\s+/g, " ").trim();
  return clean.length > MAX_TITLE_LENGTH ? `${clean.slice(0, MAX_TITLE_LENGTH - 1)}…` : clean;
}

/** The name of the project folder shown in titles: the last path element, or the whole path for a root. */
export function projectFolder(directory: string): string {
  const parts = directory.split("/").filter(Boolean);
  return parts.length ? parts[parts.length - 1] : directory;
}

/** The tooltip of a tab: instance ID and absolute project path. */
export function tooltip(instanceId: string, projectPath: string): string {
  return `Instance: ${instanceId}\nProject: ${projectPath}`;
}

/** An option a restart changes, staged through a header pill. */
export type RestartChange = "dockerOn" | "dockerOff" | "unrestrictedOn" | "unrestrictedOff";

const CHANGE_TEXT: Record<RestartChange, string> = {
  dockerOn: "Docker-in-Docker enabled",
  dockerOff: "Docker-in-Docker disabled",
  unrestrictedOn: "unrestricted network enabled",
  unrestrictedOff: "unrestricted network disabled",
};

/**
 * The question of the restart confirmation, e.g. `Restart 'claude' in 'my-project' with unrestricted network
 * disabled and Docker-in-Docker enabled? The agent session ends and a new sandbox starts in this tab.`
 *
 * @param changes        the options the restart changes, in the order of the header pills
 * @param runtimeEntries network entries added with `hole modify` (`runtimeEntryCount` of `hole list`)
 * @param continuesSession the tab tracks the agent's session
 */
export function restartQuestion(
  config: SandboxConfig,
  folder: string,
  changes: RestartChange[],
  runtimeEntries: number,
  continuesSession = false,
): string {
  const changed = changes.length ? ` with ${join(changes.map((c) => CHANGE_TEXT[c]))}` : "";
  const lost =
    runtimeEntries <= 0
      ? ""
      : ` ${runtimeEntries} ${runtimeEntries === 1 ? "network entry" : "network entries"} added with 'hole modify' will be lost.`;
  return (
    `Restart '${agentSpec(config)}' in '${folder}'${changed}? ` +
    (continuesSession
      ? "The sandbox restarts and the agent continues its current session when it can."
      : "The agent session ends and a new sandbox starts in this tab.") +
    lost
  );
}

function join(items: string[]): string {
  return items.length === 1 ? items[0] : `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}
