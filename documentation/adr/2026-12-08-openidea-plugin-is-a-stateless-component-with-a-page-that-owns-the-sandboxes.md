---
title: The OpenIDEA plugin is a stateless Rust component with a Preact page that owns the sandboxes
date: 2026-12-08
updated: 2026-12-09 22:30
status: accepted
kind: feature
issues: []
prs: []
areas: [crates/hole-core/src, crates/hole-plugin/src, web-src/src, web-src/src/session, web-src/src/terminal, web-src/src/dialogs, plugin.toml, settings.schema.json, scripts/]
supersedes: []
superseded-by: []
relates: [2026-12-09-plugin-adds-the-login-shell-variables-a-pty-lacks, 2026-12-09-pages-port-openidea-controls-and-draw-their-own-popups]
---

# The OpenIDEA plugin is a stateless Rust component with a Preact page that owns the sandboxes

The Hole plugin for OpenIDEA rewrites the IntelliJ plugin (`jetbrains-ide-hole-plugin`) for a platform whose plugins
are WebAssembly components with a Rust SDK and HTML pages. The *Hole* tool window is a Preact + TypeScript page that
runs every sandbox as `hole start` in a PTY session of its own and holds all long-lived state; the Rust component is a
stateless worker that answers the page's requests (probe, settings, arguments, files, storage, dialogs). All Hole
logic lives in the SDK-free crate `hole-core`, tested natively against the fake `hole`. This record keeps the forks
of that design and the platform limits that forced them.

## Why

OpenIDEA's plugin API (1.21, OpenIDEA 0.1.58) differs from IntelliJ's in ways that decide the architecture:

- **The component may be reclaimed** after 5 idle minutes, and a call has a wall-clock budget (5 s, 60 s inside
  `host::begin_task`); exceeding it crashes the instance, which ends every PTY of the page — every sandbox.
- **PTY sessions belong to the web frame** that spawned them (at most 8 per plugin and window); a page reload, moving
  the tool window, a plugin reload or a grant change ends them.
- **No file system or environment of its own**: WASI without preopens; files through `fs.*` / `project.*` grants,
  programs through pinned `process:<name>` grants. The `fs` API cannot create directories or delete anything.
- **A view message reaches that view's page in every IDE window**; there is no client id.
- **A plugin cannot write its own settings**, and a call may not wait for the user.

## Decisions taken

| Decision | Why | Detail |
|----------|-----|--------|
| The page owns the sandboxes; the code keeps nothing between calls | PTYs belong to the frame, and the code may be reclaimed at any time | `documentation/developer/architecture.md` *Who owns what* |
| Every Hole command runs through `HostCliRunner` with a deadline (budget − 1 s) and is killed then | A call over its budget crashes the instance and ends every sandbox | `crates/hole-plugin/src/host_runner.rs` |
| The page calls the code regularly while a PTY lives and never relies on `pty-exit` alone | An idle reclaim kills the page's PTYs silently (spike item 12) | `session/poller.ts`, `session/manager.ts` (gone from `hole list` → *Exited* after 5 s) |
| Stop = `pty-kill`; no *Stopping…* state, no *Force Stop* | The PTY bridge has only kill (SIGHUP, SIGKILL after 1.5 s); Hole treats SIGHUP like SIGINT | README *Known limitations* |
| Terminal: `@xterm/xterm` built from source; OSC 52, path links and image paste on top of it | Web pages get no terminal component from the IDE | `web-src/src/terminal/` |
| Page framework: Preact + TypeScript + Vite (D2) | Many stateful widgets; React-compatible markup of OpenIDEA's own components can be borrowed | `web-src/` |
| API target `^1.21`, SDK at tag `v0.1.58` (D3) | The last released API with popup dialogs (`popup = true`); the pages no longer use them ([2026-12-09](2026-12-09-pages-port-openidea-controls-and-draw-their-own-popups.md)) | `plugin.toml`, `Cargo.toml` |
| Per-instance folders under `fs::plugin_dir()`, created with `mkdir -p` (`process:mkdir`) and removed with `rm -rf` (`process:rm`), optional (D4) | The `fs` API cannot create or delete directories, and Hole skips a missing `--library` folder | `crates/hole-plugin/src/folders.rs` |
| Favourites in `host::storage` (`favourites/global`, `favourites/project/<FNV-1a of the root>`) (D5) | Storage has no project scope and keys are at most 256 bytes | `crates/hole-plugin/src/store.rs` |
| Network and Libraries are modal web dialogs with in-page Add inputs | Plugin dialogs are pages; a second native prompt would block the poll of every sandbox | `web-src/src/dialogs/` |
| Cross-window: request ids carry a page token; dialogs carry the opener's `origin`; commands use the tool window used last | A view message reaches every window's page | `host/channel.ts`, `main.tsx` |
| Files outside the project open in the system editor (`open -t` / `xdg-open`), else their path is copied (decision 9) | The IDE editor opens only project files for a plugin | `crates/hole-plugin/src/files.rs` |
| Session tracking is split at its questions: `sessionOffer` → the page asks → `prepareStart` with `tracking` decides again from fresh facts | A call may not wait for the user (the IntelliJ start blocked a background thread on its popups) | `crates/hole-plugin/src/router/tracking.rs` `session_offer`, `router/start.rs` `track` |
| The consent is a settings choice *Ask / Track / Don't track* plus the stored answer to the question | The plugin cannot write its settings, so a checkbox the question sets is impossible | `settings.schema.json`, `crates/hole-plugin/src/sessions.rs` |
| Split panes are a tree of tab ids in the page, apart from the manager's tabs; a terminal is re-parented when its tab moves | The page owns the PTYs, so moving a tab must not touch its session; the IDE's split is not available to plugin views | `web-src/src/session/panes.ts`, `App.tsx`, `ui/paneDrag.ts` |
| Listing agent sessions stops 10 s before the call's budget | Transcripts are read whole through the host; a large project could outlive the budget | `sessions.rs` `HostFiles` |

## Rejected outright

| Option | Rejected because | Revisit if |
|--------|------------------|------------|
| Holding sandboxes (or any state) in the component | It may be reclaimed after 5 idle minutes, and its PTY calls cannot outlive a call | The API gets long-lived plugin processes |
| `host::run_command` for Hole | It has no timeout; one hanging `hole` call would crash the instance | The host enforces a per-command timeout |
| `host::start` for Hole's output | It may drop the head of a long output; `start_stream` keeps all of it | — |
| Acknowledging PTY output to slow a burst down | The bridge never pauses the program; a fast burst over 256 Ki queued units ends the session anyway (spike item 2) | OpenIDEA adds back-pressure to the PTY bridge |
| Reading the shell environment per start (IntelliJ `ShellEnvironment`) | The component has no environment; OpenIDEA reads the login shell at startup and on *File › Reload Environment* | The API exposes a re-read |
| A native confirm/pick for in-page questions | It blocks the plugin while open, and with it the poll of every sandbox | — |
| HTML drag and drop for moving tabs between panes | In the web view a `draggable` tab can be picked up, but no drop target accepts it (OpenIDEA 0.1.58, macOS host); pointer events and `elementFromPoint` do it instead | The web view supports HTML drag and drop |
| Split panes with the IDE's tool-window split | Plugin views cannot use it, so the panes are drawn in the page (`session/panes.ts`) | The API lets plugin views split |
| Sharing project favourites through the project (`.idea/hole.xml`) | No project-scoped storage; writing a file into the project needs `project.write` for every user | Users ask for shared favourites |
| `fs.write` into `~/.hole` for the per-instance folders | A broad write grant for what the private plugin directory does without one | — |
| Pre-creating `events.jsonl` with the plugin's file API | Files the plugin creates are owner-only; a container user with another UID could not append | — |
| `serde_json` `arbitrary_precision` to keep numbers as written in settings edits | It changes number deserialisation for every crate in the component, the SDK and `#[serde(flatten)]` included | Hole's settings gain numbers with exponents or beyond 64 bits |

## Key technical details

- Entry points: `crates/hole-plugin/src/lib.rs` (view and command events, the `closed` event of a dialog),
  `router/mod.rs` (`handle_message` — generic over `CliRunner`, so its tests run against the fake `hole`),
  `web-src/src/main.tsx` (tool window), `web-src/src/dialogs/page.tsx` (dialogs).
- The page ↔ code protocol (`protocol.rs` / `protocol.ts`) is pinned by the fixtures in `tests/protocol/`, parsed by
  both test suites; a plugin message never has an `op` key (the host's PTY protocol shares the channel).
- `hole-core` touches nothing of the machine: document contents instead of paths, the home directory (from
  `hole settings get global` with `HOLE_SETTINGS_FILE` empty) and the environment as parameters.
- Will look like a bug: an exited or vanished tab ends as *Exited* without a code after 5 s out of `hole list`; a
  restart prepares first and kills the old program only then; `dialog/<id>` and `close-offer/<dialog>` are one key per
  dialog for every IDE window.
- The session hook command (`SESSION_HOOK_COMMAND`) must stay byte-identical: Codex trusts it by hash.

## Verification

- `cargo test` (hole-core 142 + 1 ignored `real_hole`, hole-plugin 53) against the fake `hole`, `cargo clippy -D
  warnings`, `pnpm -C web-src test` (113) and `lint`, `scripts/build.sh` with `openidea-plugin check` — all green in the
  development sandbox (Linux) on 2026-12-08.
- The M1 spike on a macOS host with OpenIDEA 0.1.58 and Hole 2.8.0 (2026-12-08): results in
  `documentation/developer/platform.md` (*Spike*), decision *go*.
- The developer ran the manual scenarios on the host and found no failure except tab drag and drop: an HTML drag
  was picked up but could not be dropped in the web view (replaced by pointer events; not yet re-run).
- **Not yet run:** the pointer drag of tabs in OpenIDEA, the release workflow (no remote yet), Linux with a container user of
  another UID for the session hook folder.

## Consequences & open follow-ups

- Users lose every sandbox on a plugin reload or update, a grant change, a project switch, a page reload or moving
  the tool window (README *Known limitations*); only OpenIDEA changes can remove these.
- After every `hole update` the user re-approves `hole` (`process:hole` is pinned by hash).
- A burst of more than 256 Ki characters of output, or a paste of more than 64 Ki into a program that does not read,
  ends the sandbox.
- A command run from window B's editor while window A's tool window was focused last starts in A (the active-window
  token is the last focused tool window).
- Panes are not kept across a page reload (nor are the sandboxes); a `+` clicked counts only for the next start, at
  most 10 minutes.
- *Libraries…* stays disabled for an exited tab although it can be restarted from its header.
- A refused `fs.write` / `project.write` shows only after the runtime add (the API has no capability query).
- Session tracking reads only `~/.claude` / `~/.codex`; an agent folder elsewhere is not tracked.
- Agent session files are read whole through the IDE (16 MiB cap): a longer Claude transcript is not offered and a
  Restart does not continue it; the reference reads only a file's head. `HostFiles::list` / `modified` use the `fs`
  grants only, so an agent folder inside the IDE project lists nothing. The project directory is not resolved to its
  real path (Claude encodes the real one).
- *New Session* chosen while the sessions load does not cancel the listing; `prepareStart` waits behind it.
- A link to a file outside the project opens it with `xdg-open` / `open -t`; the path was printed by the sandbox, and
  on Linux `xdg-open` acts by the file's type. Copying the path instead for link clicks was considered and deferred.
- The status bar item `hole-clipboard` (*Hole: copied N characters…*) stays until the window closes; an OSC 52
  payload over xterm.js's own 10 M limit is dropped by xterm.js without the *too large* status.
- A pasted image of up to 10 MB is about 13 Mi characters in one page message; the spike measured messages only up
  to 4 Mi.

## Timeline

- **2026-12-08** — analysis and plan; repository, toolchain and CI set up; M1 spike *go* on macOS; M2–M8 implemented
  on `dev` with Fable reviews of each milestone and their fixes; M9 (split panes) added on request the same day, reviewed and fixed.
