---
title: The plugin adds the login-shell variables a PTY lacks, found by printenv in a PTY and as a process
date: 2026-12-09
updated: 2026-12-09 23:03
status: proposed
kind: fix
issues: []
prs: []
areas: [crates/hole-core/src/environment.rs, crates/hole-plugin/src/router/start.rs, crates/hole-plugin/src/protocol.rs, web-src/src/terminal/ptyEnvironment.ts, web-src/src/session/manager.ts, web-src/src/host/runtime.ts, plugin.toml]
supersedes: []
superseded-by: []
relates: [2026-12-08-openidea-plugin-is-a-stateless-component-with-a-page-that-owns-the-sandboxes]
---

# The plugin adds the login-shell variables a PTY lacks, found by printenv in a PTY and as a process

`hole start` runs as a PTY program, and OpenIDEA gives a PTY program only the IDE's own environment. The plugin
therefore adds the login shell's variables itself:

- Before the first start, the page runs `printenv` in a PTY and keeps the variable names.
- Every `prepareStart` runs `printenv` as an ordinary process and answers with the variables the PTY lacks (`shellEnv`).
- The page adds them to the PTY's environment. If the IDE refuses them, it starts once more without them.

Everything that fails falls back to the start as it was before.

## Why

A variable from `~/.zshrc` that Hole's settings reference (`"PROJECT_PATH": "$PROJECT_PATH"`) reached the sandbox
literally. Hole expands `$VAR` from its own process environment and leaves an undefined one as written.

OpenIDEA reads the login shell (`$SHELL -ilc`) at startup, but it uses the result in two different ways:

- **A process gets it.** A process started through the plugin process API runs through `ide_core::process::prepare`
  → `host_env`, which adds the shell's variables the IDE process lacks.
- **A PTY program does not.** It gets `spawnable_host_vars_in`: the IDE process environment plus the overlay.
  On macOS an IDE launched from the Dock takes only `PATH` from the shell into its own process.

So `hole settings resolve` saw `PROJECT_PATH`, but `hole start` did not. The developer confirmed that *File › Reload
Environment* works around it: a reload also writes the shell's variables into the overlay. This was seen at `v0.1.58`
and on `main`. We cannot tell whether it is a bug or intended, so we did not rely on an upstream fix.

### Previous state

The page spawned `hole start` with `env: {TERM}` only. `platform.md` claimed that PTY children get the login shell's
variables; the spike never measured it.

## Options considered

### Option A — `printenv` in a PTY and as a process, the difference in the PTY's `env` (chosen)

- **Pros:**
  - `hole` stays the PTY program, under its pinned grant, with no shell and no wrapper.
  - The values never appear in an argument list.
  - The difference is exactly what OpenIDEA's own `shell_env` would add, so `HOLE_RUNTIME`, `HOLE_SETTINGS_FILE` and
    `DOCKER_HOST` from rc files reach Hole too, not only the `$VAR`s in settings.
  - It fails open everywhere.
- **Cons:**
  - A new optional permission (`process:printenv`, labelled high risk by the IDE). A package update asks for it on
    the install page; a linked folder does not, so in development it stays off until switched on by hand (that is
    how the first host test failed). Without it the page notifies once that the sandboxes start without the shell
    variables. It was made required for a while and turned back: the install page already asks for each optional
    capability, and a declined one is told about, so forcing it on every user bought nothing.
  - One PTY slot is used briefly per page.
  - At most 64 variables of at most 4 KiB each.
  - The values are those of the IDE's last shell read (IDE start or Reload Environment), not fresh per start.

### Option B — the IntelliJ plugin's approach: run `$SHELL -l -i -c 'env -0'` before every start (declined)

- **Rejected because:**
  - The component has no environment, so it cannot know `$SHELL`.
  - A `process:<program>` grant is fixed in the manifest and pinned to one file, so the plugin would have to request
    `process:zsh`, `process:bash`, `process:fish`, … in advance.
  - Even with the values in hand, the PTY may only add names, so the plugin would still need Option A's list of the
    PTY's names.
- **Revisit if** OpenIDEA offers a "run in the user's login shell" API.

### Option C — names Hole's settings reference only (declined)

- **Rejected because:** Hole reads far more than the `$VAR`s in its settings: `HOLE_RUNTIME`,
  `HOLE_SETTINGS_FILE` / `HOLE_PROJECT_SETTINGS_FILE`, `HOLE_BUILD_PROGRESS`, `CLAUDE_CONFIG_DIR`, the container
  runtime's own variables, and `setupHost` hooks that run on the host. Forwarding only the referenced names would fix
  the report and leave the same bug for those.

### Option D — `env NAME=value … hole start …` as the PTY program, under `process:env` (declined)

- **Pros:**
  - No PTY name list is needed: `env` arguments may repeat inherited names.
  - About 230 variables fit instead of 64.
- **Rejected because:**
  - `hole` would no longer be the pinned program: `env` resolves it on `PATH`, which defeats the IDE's
    re-approval after `hole update`.
  - The values (API keys) would sit in an argument list.
  - A `process:env` grant lets the plugin start any program. For the same reason the listing uses `printenv`, not
    `env -0`.

### Option E — wait for an OpenIDEA fix (declined for now)

- **Rejected because:** we cannot tell whether OpenIDEA intends this, and users hit it today.
- **Revisit if** OpenIDEA passes `shell_env` to PTY programs. This record is then superseded: delete
  `environment.rs`, `ptyEnvironment.ts`, `shellEnv` and the permission.

## Decision

**Chosen: Option A.** It is the only option that keeps `hole start` the pinned PTY program and reaches every variable
Hole reads.

## Key technical details

- `crates/hole-core/src/environment.rs` — `read_missing` returns the process listing minus the page's names, filtered:
  - the terminal's own names are dropped: `TERM`, `COLORTERM`, `TERM_PROGRAM`, `TERM_PROGRAM_VERSION`, `PWD`, `OLDPWD`, `SHLVL`, `_`;
  - so are the loader names OpenIDEA refuses after `v0.1.58` (`is_loader_env` on `main`, copied whole: `LD_*`,
    `DYLD_*`, `NODE_OPTIONS`, `JAVA_TOOL_OPTIONS`, `BASH_ENV`, `ENV`, …);
  - values over 4 KiB are skipped;
  - at most 64 are kept, `HOLE_*` first, then by name.
- **Multi-line values.** macOS' `printenv` has no `-0` and takes a single name. A listing with any line that is not
  `NAME=…`, or with a name twice, is therefore read again name by name (one process per candidate; an exported bash
  function is enough to trigger it). A name that cannot be read is left out. A listing whose every line looks like an
  assignment and has no duplicate is trusted, although a value such as `"a\nB=c"` with no real `B` adds a bogus `B`.
- **The page's names** (`terminal/ptyEnvironment.ts`): a successful listing is cached for the page's life. That is
  valid because the add-only check compares against the IDE's process environment, which does not change after
  startup. A name the overlay adds after a Reload is not refused, and it carries the same value. A failed listing (no
  grant, a 2 s timeout, a PTY the IDE ended) is not cached and runs again at the next start.
- **Refused variables.** A `pty-error` before any output of a start with `shellEnv` respawns that start without it
  (`Tab.withoutShellEnv`). The instance ID and the folders stay, because Hole never ran. The user is notified (once per
  page) only when that start prints something, and later starts of the page go without the variables. A `pty-error`
  for another reason, such as `hole` awaiting re-approval after `hole update`, fails the respawn as well and is
  reported as itself.
- **Secrets.** Values cross code → page → host. They are never logged (only counts and the error naming the command
  are) and never kept beyond the running attempt. The `Debug` of `PrepareStartReply` omits them.

## Verification

- **Rust:** `environment::tests` (real GNU `printenv` with a controlled environment):
  - the difference;
  - terminal and loader names dropped;
  - a multi-line value whose second line looks like an assignment, read exactly;
  - a value line repeating a real name, which never replaces it;
  - the limits and their priority;
  - a failed listing.
- **Rust:** `router::tests::prepare_start_adds_the_login_shell_variables_the_pty_lacks` (the regression, at the reply
  level; without `inheritedEnv` nothing is added). The protocol fixtures carry `inheritedEnv` / `shellEnv`.
- **vitest:**
  - `ptyEnvironment.test.ts`: names only, `printenv` with no added variables; `null` on refusal, error, non-zero exit
    and timeout; the refusal callback only for a host error.
  - `manager.test.ts`: the merged `env`; a single respawn without the variables after a refusal, notified only once
    it prints; one ordinary notification when the respawn fails too; later starts turned off; no respawn once output has arrived.
- **Host test, 2026-12-09:** the developer confirmed on the macOS host that the variables reach the sandbox once
  `process:printenv` is granted.
- **Still to do before `accepted`:** a manual check on the macOS host, quoting the OpenIDEA and Hole versions:
  - OpenIDEA launched from the Dock with `PROJECT_PATH` only in `~/.zshrc`, so `$PROJECT_PATH` expands without a Reload;
  - OpenIDEA launched from a terminal (no refusal, nothing added);
  - after a Reload;
  - with `process:printenv` off (one notice, starts as before);
  - the first start after more than 5 idle minutes.

## Consequences & open follow-ups

- The variables are as fresh as the IDE's last shell read, not read per start as in the IntelliJ plugin.
- After one refusal the page sends no names for the rest of its life, so a project environment (direnv) that removes
  an IDE variable costs one double spawn per page, not one per start; that project then gets no variables.
- Any `pty-error` before the first output counts as a refusal (the text is localised, never branched on): a transient
  one (e.g. a PTY write failing before the program printed) respawns the start without the variables, at once and
  with the same instance ID, and turns them off for the page. A lasting one fails the respawn too and shows as itself.
- If more than 64 variables are missing, the cut is alphabetical after `HOLE_*` and only logged as a count, so a
  variable the settings reference may be dropped. Prioritising the names the settings reference was deferred.
- The plugin adds no `TERM` of its own: the host sets it in every PTY, and an IDE launched from a shell (e.g. a
  development build) has `TERM` in its environment, so the plugin's `TERM` was refused on every start, including
  the respawn without the shell variables. Every name sent must be absent from the IDE's own environment, not
  merely from the PTY listing.
- The PTY listing is not trustworthy as the IDE's names. The exit of the page's `printenv` can overtake its last
  output (two IPC paths, see platform), and the sorted environment then loses its tail — in a mise shell the
  `__MISE*` names, which the code added and the IDE refused, so the start went without any variable. A project
  environment that removes an IDE variable has the same effect (the code's `printenv` runs without it). The page
  therefore probes `shellEnv` with `printenv` before the start and bisects on a refusal, rather than trusting the
  listing; retrying the listing or a sentinel variable sorted last were set aside because neither covers the
  project-environment case. Names learned as refused go to `inheritedEnv`; the first start may still lose real
  variables to the 64 cut when the listing missed many names.
- `LANG`: when the IDE lacks it, its terminal sets `en_US.UTF-8`, the PTY listing has it, and the login shell's
  `LANG` is not added.
- OpenIDEA resets a page's PTYs when the plugin's status changes. If that reset after an activating call (the first
  start after 5 idle minutes) lands after the call's reply, it can end the page's `printenv`. That start then goes
  without the variables, and the next start lists them again. The same timing would also end `hole start` itself,
  an existing risk of the platform record.

## Timeline

- **2026-12-08** — reported from the first OpenIDEA test; root cause found in OpenIDEA sources.
- **2026-12-09** — implemented on `dev`; the first host test failed because a linked folder never asks for a new
  optional capability; `process:printenv` was briefly required, then optional again with a notice when it is off.
