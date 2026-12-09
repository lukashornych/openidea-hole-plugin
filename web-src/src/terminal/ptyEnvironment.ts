/**
 * The variable names a PTY program of this page gets: `printenv` run once in a PTY. A PTY program gets only
 * the IDE's own environment, not the login shell's variables a process gets, and the code adds the missing
 * ones to `hole start`; it needs these names because the IDE refuses a PTY variable the IDE's environment
 * already has. Only the names are kept, never the values.
 */
import type { Pty } from "../session/manager";

export const PRINTENV_PROGRAM = "printenv";
/** How long the listing may take (it takes milliseconds) before the start goes on without the variables. */
export const LIST_TIMEOUT_MS = 2_000;
/** More output than any environment has; the listing is abandoned beyond it. */
const OUTPUT_LIMIT = 1024 * 1024;

const ASSIGNMENT = /^([A-Za-z_][A-Za-z0-9_]*)=/;

let attempts = 0;

/** The names of a `printenv` listing; a line of a multi-line value that looks like `NAME=…` counts too. */
export function namesOf(listing: string): string[] {
  const names = new Set<string>();
  for (const line of listing.split("\n")) {
    const match = ASSIGNMENT.exec(line);
    if (match) names.add(match[1]);
  }
  return [...names].sort();
}

/**
 * The names of a PTY's environment; null when they cannot be listed (no grant, an error, a timeout). `refused` gets
 * the host's error when `printenv` could not run at all (e.g. its permission is off).
 */
export function listPtyEnvironment(
  pty: Pty,
  refused: (message: string) => void = () => {},
  timeoutMs = LIST_TIMEOUT_MS,
): Promise<string[] | null> {
  return new Promise((resolve) => {
    const sessionId = `env-${++attempts}`;
    let output = "";
    let done = false;
    const finish = (names: string[] | null) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      resolve(names);
    };
    const timer = setTimeout(() => {
      console.warn("printenv in a PTY did not finish in time");
      pty.kill(sessionId);
      finish(null);
    }, timeoutMs);
    const spawned = pty.spawn(
      sessionId,
      { program: PRINTENV_PROGRAM, args: [], env: {}, cols: 200, rows: 24 },
      {
        data(data) {
          output += data;
          if (output.length > OUTPUT_LIMIT) {
            pty.kill(sessionId);
            finish(null);
          }
        },
        exit: (code) => {
          if (code !== 0) console.warn(`printenv in a PTY ended with ${code}`);
          finish(code === 0 ? namesOf(output) : null);
        },
        error: (message) => {
          console.warn(`printenv in a PTY failed: ${message}`);
          if (!done) refused(message);
          finish(null);
        },
      },
    );
    if (!spawned) finish(null);
  });
}
