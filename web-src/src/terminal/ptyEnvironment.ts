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

/** How long a probe may take before the variables go unchecked (the manager's fallback still applies). */
export const PROBE_TIMEOUT_MS = 2_000;

let probes = 0;

/** Whether the IDE accepts `env` for a PTY of this page: `printenv` spawned with it; null when it did not answer. */
function probe(pty: Pty, env: Record<string, string>, timeoutMs: number): Promise<boolean | null> {
  return new Promise((resolve) => {
    const sessionId = `env-probe-${++probes}`;
    let done = false;
    const finish = (accepted: boolean | null) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      resolve(accepted);
    };
    const timer = setTimeout(() => {
      pty.kill(sessionId);
      finish(null);
    }, timeoutMs);
    const spawned = pty.spawn(
      sessionId,
      { program: PRINTENV_PROGRAM, args: [], env, cols: 200, rows: 24 },
      { data() {}, exit: () => finish(true), error: () => finish(false) },
    );
    if (!spawned) finish(null);
  });
}

/**
 * The part of `env` the IDE accepts in a PTY of this page, and the names it refused. The IDE refuses a name its
 * own environment has, which a `printenv` listing can miss (the IDE may deliver its exit before its last
 * output, and the listing loses its alphabetical tail). The IDE checks the variables before anything runs, so
 * the probes are cheap: one when all are accepted, else halves until each refused name is found. Unanswered
 * probes leave the variables as they are.
 */
export async function acceptedEnvironment(
  pty: Pty,
  env: Record<string, string>,
  timeoutMs = PROBE_TIMEOUT_MS,
): Promise<{ env: Record<string, string>; refused: string[] }> {
  const refused: string[] = [];
  let unanswered = false;
  const keep = async (names: string[]): Promise<string[]> => {
    if (unanswered) return names;
    const accepted = await probe(pty, Object.fromEntries(names.map((name) => [name, env[name]])), timeoutMs);
    if (accepted === null) unanswered = true;
    if (accepted !== false) return names;
    if (names.length === 1) {
      refused.push(names[0]);
      return [];
    }
    const half = Math.ceil(names.length / 2);
    return [...(await keep(names.slice(0, half))), ...(await keep(names.slice(half)))];
  };
  const names = Object.keys(env);
  if (!names.length) return { env, refused };
  const kept = await keep(names);
  if (refused.length) console.warn(`The IDE refused ${refused.length} login-shell variables; they are left out`);
  return { env: Object.fromEntries(kept.map((name) => [name, env[name]])), refused };
}
