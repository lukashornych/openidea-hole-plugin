/** Validation of the sandbox form (New Sandbox, Edit Favourites), free of the DOM. */
import type { SandboxConfig } from "../protocol";

export type Field = "agent" | "profile" | "projectPath" | "library" | "name";

export interface Problem {
  field: Field;
  /** The row of a library, -1 otherwise. */
  index: number;
  message: string;
}

/**
 * What the code found out about the form's values (`formChecks`), for the settings links, the suggestions
 * and the validation. A fact the plugin may not check (a folder outside what it may read) is unknown.
 */
export interface FormChecks {
  /** The project path the checks were made for (as typed). */
  projectPath: string;
  /** The resolved project directory; null when the value is not a valid path or `~` cannot be resolved. */
  projectDirectory: string | null;
  /** Whether it is a directory; null when the plugin cannot tell. */
  projectDirectoryExists: boolean | null;
  globalSettings: { path: string; exists: boolean } | null;
  projectSettings: { path: string; exists: boolean } | null;
  /** Library paths (as typed) known not to exist. */
  missingLibraries: string[];
  agents: string[];
  profiles: string[];
  /** The settings turn the Docker-in-Docker sidecar on (`container.docker`). */
  dockerBySettings: boolean;
}

const NAME = /^[a-z0-9][a-z0-9-]*$/;

/**
 * Validates the form. `checks` may be missing or made for an older value while they are gathered: the path
 * checks are skipped then. `projectPathOptional` is the favourite form, where an empty path means "choose at
 * every start".
 */
export function validate(
  config: SandboxConfig,
  checks: FormChecks | undefined,
  projectPathOptional = false,
): Problem[] {
  const problems: Problem[] = [];
  const agent = config.agent.trim();
  if (!agent) problems.push({ field: "agent", index: -1, message: "Choose an agent." });
  else if (!NAME.test(agent)) problems.push({ field: "agent", index: -1, message: "Agent names consist of a-z, 0-9 and '-'." });
  const profile = config.profile.trim();
  if (profile && !NAME.test(profile)) {
    problems.push({
      field: "profile",
      index: -1,
      message: "Profile names consist of a-z, 0-9 and '-' and start with a letter or digit.",
    });
  }
  const path = config.projectPath.trim();
  const current = checks !== undefined && checks.projectPath === config.projectPath;
  if (projectPathOptional && !path) {
    // chosen at every start
  } else if (path.startsWith("~") && path !== "~" && !path.startsWith("~/")) {
    problems.push({ field: "projectPath", index: -1, message: "Only ~ and ~/… are expanded. Use an absolute path." });
  } else if (current && checks.projectDirectory === null && !path.startsWith("~")) {
    problems.push({ field: "projectPath", index: -1, message: "Not a valid path." });
  } else if (current && checks.projectDirectoryExists === false) {
    problems.push({ field: "projectPath", index: -1, message: "Directory does not exist." });
  }
  if (checks) {
    config.libraries.forEach((library, index) => {
      if (library.path.trim() && checks.missingLibraries.includes(library.path.trim())) {
        problems.push({ field: "library", index, message: "Path does not exist." });
      }
    });
  }
  return problems;
}
