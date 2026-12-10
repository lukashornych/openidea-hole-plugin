# Architecture

How the behaviour of the [specification](specification.md) is implemented. The platform facts it builds on are in
[platform](platform.md); the rules every change follows are in [guidelines](guidelines.md).

## Who owns what

- **The page owns the sandboxes.** The tool window page (`web-src/`) holds the tabs, the terminals (PTY sessions
  belong to the frame that spawned them) and the `hole list` poll timer. It is the only long-lived state.
- **The code is a stateless worker.** The component (`crates/hole-plugin`) answers the page's requests: it runs
  Hole and git, and later reads and edits settings files, storage, dialogs and notifications. The host may reclaim
  it after 5 idle minutes, so it keeps nothing between calls — not even the result of the Hole probe; every start
  (`prepareStart`) probes again.
- **All Hole logic lives in `hole-core`.** `hole-plugin` adapts it to the host and holds no decisions of its own.

## Crates

### `hole-core` — pure Rust, no SDK

The crate is compiled into the component, which has no file system, no environment and no processes of its own
(WASI without preopens). So nothing in `hole-core` touches the machine: it takes document contents instead of paths,
the home directory and the environment as parameters, and runs programs through the `CliRunner` trait.

| Module | What |
|---|---|
| `cli` | `CliRunner` (run a program with a timeout), `CliResult` (Hole's `[ERROR]` line), `CliError` (kind, command, exit code; never the environment) |
| `model` | `SandboxConfig` and `Library` (serde, defaults for missing fields), `InstanceInfo`, `InstanceStatus`, `NetworkSetting`, `NetworkEntry`, `BlockedName`, `ResolvedSettings` |
| `hole::version` | `HoleVersion` (parses `hole version`), the gates (2.6.0 minimum, 2.8.0 `settings resolve`), `HoleCapability` and the probe |
| `hole::command` | the argument lists of every Hole command (`hole start` flag order, debug variant, paste and session folders, a builtin agent's own arguments such as Codex's `--no-alt-screen`), the agent-argument splitter |
| `hole::list`, `hole::modify` | lenient parsers of `hole list --json` and `hole modify … --json`, and their clients (`modify` exit codes → `ModifyFailure`) |
| `hole::settings`, `hole::resolve` | `hole settings get` / `create` (the path from Hole's error for a missing file; the get → ask → create → get flow) and `hole settings resolve` |
| `hole::locator` | built-in agents, profile names of settings documents, a typed project path resolved against the IDE root |
| `hole::entries`, `hole::libraries` | edits of `network.*` and `libraries` in a settings document |
| `hole::start` | `prepare_start`: probe, `settings resolve` (2.8.0+), instance ID and arguments of a start, or the notification that refuses it |
| `hole::instance_id` | instance IDs (`[a-z0-9]{6}`) from a caller-supplied random source |
| `paths` | Hole's path rules (`$VAR` expansion, `~`, relative paths) and lexical normalisation |
| `git` | `git worktree list --porcelain` and the linked-worktree rule |
| `environment` | the login-shell variables a PTY lacks (`read_missing`: `printenv` minus the page's names, within the PTY's limits) |
| `agent` | agent sessions: `AgentKind` (hook and resume arguments, session ID shape), `AgentHome::find` (the host folder of the agent's sessions by Hole's mount rules), the Claude transcript and Codex rollout readers over the `AgentFiles` trait, `current_session` (the hook's last event), `args_conflict`, `tracked_home` (why a start is not tracked), `ResumePolicy` / `resume_id`; files: `mod.rs` (kinds, hook, conflicts, resume), `home.rs` (`AgentHome`), `claude.rs`, `codex.rs`, `lines.rs` (bounded JSON-lines reads) |
| `testing` | native only (`testing` feature): the std `CliRunner`, the fake `hole` harness, temporary directories, samples |

`Hole<'_, R: CliRunner>` is the client: one method per Hole command, each with a time budget (`*_TIMEOUT`). The
budgets are upper bounds; the host runner cuts them to what is left of the call (below).

**Lenient parsing.** JSON printed by Hole is read field by field from `serde_json::Value`, never with
`#[derive(Deserialize)]`: a missing or mistyped field gets an empty default instead of failing the whole document,
so a newer or older Hole cannot break a poll. Times stay RFC 3339 strings (`None` when invalid); the page computes
uptimes from them.

**Secrets.** `hole settings resolve` output and agent arguments can hold literal secrets: `ResolvedSettings`,
`ResolveError`, `SandboxConfig` (its `agent_args`) and `SessionHook` (its arguments) print no such content in
`Debug`, and a parse failure never carries the parser's message (it can quote the input). Hole's own
message of a failed `resolve` is for the user only, never for the log.

**Settings edits.** `entries` and `libraries` parse the whole document, change one key and write it back with
Hole's formatting: two-space indent, key order kept (serde_json's `preserve_order`; removals use `shift_remove`), a
trailing newline. Untouched values keep their form, except numbers serde_json cannot keep as written: one with an
exponent comes back as a decimal (`1e3` → `1000.0`) and an integer beyond 64 bits as a float
(`123456789012345678901234` → `1.2345678901234567e+23`); Hole's settings have no such numbers. serde_json's
`arbitrary_precision` would keep them, but it changes how numbers deserialise for every crate in the component (the
SDK included, and `#[serde(flatten)]` in the protocol), so it is not enabled.

### `hole-plugin` — the component

| Module | What |
|---|---|
| `lib.rs` | the `Plugin`, `Views` and `Providers` exports: a page message is routed and the reply posted with `host::post_view_message` |
| `notes` | the intention *Hole: Send Selection to Sandbox…* (`Providers::code_actions` / `resolve_code_action`) and the command *Send to Hole…* of the Project view (`send_files`), below |
| `protocol` | the message types (below) |
| `router` | `handle_message(runner, text)`: parses a request, runs `hole-core`, builds the reply; generic over `CliRunner`, so its tests run against the fake `hole`. `mod.rs` is the dispatch table (one arm per request, no logic: each handler makes its own runner, so it is made where the budget needs it); the handlers live by area in `start.rs` (probe, list, start, the form's facts, `notify`), `tracking.rs` (session offer, consent, per-instance folders), `settings.rs` (settings files, `modify`, the Network and Libraries edits), `dialogs.rs` (dialog state, posted starts, favourites, recent folders, page state), `notes.rs` (`sendNote`) and `terminal.rs` (opening paths, path states, clipboard, pasted images) |
| `host_runner` | `HostCliRunner`: `CliRunner` on the host's process API |
| `files` | opening a file: the IDE editor, the system editor, or its path on the clipboard |
| `hostfs` | files through the host: the project, else the `fs.read` grants; what may not be read is unknown |
| `forms` | the facts and the preview of the sandbox form |
| `store` | the storage keys of favourites, recent folders and dialog states |
| `folders` | the plugin's per-instance folders (`<plugin dir>/paste/<id>`, `…/session/<id>`): created with `mkdir -p` (`process:mkdir`), removed with `rm -rf` (`process:rm`), only ever at paths computed from the plugin directory, a fixed name and a validated instance ID; the pasted images |
| `sessions` | session tracking on the host: `HostFiles` (`AgentFiles` through `hostfs` and the `fs.read:~/.claude` / `fs.read:~/.codex` grants), the consent (the settings page's `trackClaudeSessions` / `trackCodexSessions`: *ask*, *track*, *off*; while *ask*, the answer stored under `consent/<agent>`), the hook folder (`mkdir -p -m 777`, Claude's `claude-settings.json`), the hook's last event, the older-Hole notice (`notice/older-hole`) |
| `settings_files` | the Network and Libraries dialogs' view of the settings files and their edits (read through `hostfs`, written with `project.write` inside the IDE project or `fs.write:~/.hole`) |

**The call budget.** A call has 5 s of wall clock (60 s inside `host::begin_task`), and exceeding it crashes the
instance — which ends every PTY of the page, every sandbox. `HostCliRunner::for_call(budget)` therefore sets a
deadline at the start of the call (the budget minus a 1 s margin for parsing and replying) and never waits past it:
it starts the program with `host::start_stream` (lossless output; `host::start` may drop the head of a long one),
waits with `Child::wait` until the program ends or the deadline comes, and kills it then. `host::run_command` has no
timeout of its own and is not used. Consequences:

- `probe` and `list` run with the 5 s budget, so a Hole command gets about 4 s. A `list` on a very busy container
  engine then answers with a timeout error and the next poll tries again. `prepareStart` runs inside a task.
- A request that may need more (`hole modify add` — a gateway apply — and the other `modify` calls, like
  `prepareStart` already) must run inside `host::begin_task` with `HostCliRunner::for_call(60 s)`; killing `modify add`
  mid-apply is not acceptable.
- The deadline is wall clock from the runner's creation, while the host does not count a blocking prompt
  (`confirm`, `pick`) against the budget: a call that asks the user creates its runner after the answer.

**Grants.** `hole` and `git` run under `process:hole` (required) and `process:git` (optional). A missing grant, and a
grant for a program that is not installed, fail the start of the program: the runner reports them as
`NotRunnable`, which the probe turns into *Hole could not be run*.

## Messages

JSON over `openidea.postMessage` / `onMessage` (page) and `ViewEvent::Message` / `host::post_view_message` (code).
The same channel carries the host's own protocols keyed by `op`, so a plugin message never has an `op` key:

```
request  { "hole": 1, "kind": "request", "id": "<page's id>", "type": "<request>", …fields }
reply    { "hole": 1, "kind": "reply", "id": "<same id>", "ok": true, …payload }
         { "hole": 1, "kind": "reply", "id": "<same id>", "ok": false, "error": "<message>" }
```

The code ignores anything that is not a `hole: 1` request; a request it cannot read gets an error reply when it has
an `id`. The types are defined in `crates/hole-plugin/src/protocol.rs` and mirrored in `web-src/src/protocol.ts`;
both test suites parse the fixtures in `tests/protocol/`, so the definitions cannot drift (see
[recipes](recipes.md#add-a-page-message)).

| Request | Fields | Reply payload |
|---|---|---|
| `probe` | — | `capability: { status: supported \| unsupported \| unavailable \| notFound, message, version }` |
| `list` | `instanceId?` (validated before Hole runs, so it can never pass for an option) | `instances: InstanceInfo[]` |
| `prepareStart` | `config: SandboxConfig`, `mode: agent \| debug`, `restart`, `tracking?: { policy: new \| resume (sessionId) \| continue (exitedSession, exitedResumeFailed, runningInstance) }`, `inheritedEnv?` (the names a PTY has) | `program`, `args`, `env` (empty: the host sets `TERM`), `shellEnv` (the login-shell variables the PTY lacks), `instanceId`, `projectDirectory` (null when unknown), `pasteFolder`, `pasteOff`, `tracking: { agent, resumeId, hooked }` (null when untracked), `trackingOff` (why a start the user wants tracked is not) |
| `sessionOffer` | `config`, `mode`, `open: { instanceId, resumeId }[]` (the running tracked tabs) | `state: off` (`reason`, `olderHole`) \| `consent` (`agent`, `question`, `reason`) \| `offer` (`agent`, `sessions`, `openElsewhere`); inside a task: probe, `resolve`, the agent's files |
| `setConsent` | `agent`, `track` | — (`consent/<agent>`) |
| `dismissOlderHole` / `recheckHole` | — | — / `supported`, `text` (the answer to *I have updated*) |
| `notify` | `level: info \| warning \| error`, `title`, `body` | — |
| `checkout` | `directory` | `checkout: none \| main \| worktree \| external \| externalWorktree` (`git worktree list` of the directory and of the IDE project root: the same main worktree means the IDE project's repository, so a symlinked root still counts; `none` without git or `process:git`) |
| `settingsFile` | `scope: global \| project`, `projectDirectory` | `file: { path, exists }`; a failure is notified |
| `createSettingsFile` | as `settingsFile` (inside a task) | as `settingsFile`, the file existing |
| `openFile` | `path` | `opened: editor \| external \| copied \| no` (`files.rs`: only absolute paths; a project file → editor, never the system opener; else `xdg-open`, `open -t`; else the path to the clipboard) |
| `openUrl` | `url` | — (an error for anything but an `http(s)` URL without whitespace, at most 2,048 characters; `host::open_url`, else the link to the clipboard) |
| `copy` | `text` | — (an error without the `clipboard` permission) |
| `worktrees` | — | `projectRoot`, `worktrees` (not prunable) |
| `formChecks` | `config` | the form's facts (`forms.rs`): resolved directory and whether it is one (null: may not look), the settings files, missing libraries, agents, profiles (read from the settings files the plugin may read), `dockerBySettings` |
| `preview` | `config` | `start`, `debug`: the commands as a shell would need them typed, ID `xxxxxx` |
| `pickDirectory` | `title`, `initial?` | `path` (null when dismissed); the IDE's folder chooser holds the plugin until answered |
| `isDirectory` | `path` | `directory` (null: the plugin may not look) |
| `favourites` / `saveFavourites` | — / `project`, `global` | the stored arrays; saving posts the event `favouritesChanged` to the tool window |
| `recentFolders` / `saveRecentFolders` | — / `folders` | the stored array |
| `openDialog` | `dialog`, `state?` | — (the state is stored under `dialog/<id>`, then `host::reveal_view`) |
| `dialogState` | `dialog` | `state` |
| `startSandbox` | `config`, `mode`, `origin?` | — (posted to the tool windows as the event `startSandbox`) |
| `startInPickedFolder` | `title`, `config`, `mode`, `origin?` | `path`: the code picks the folder, records it as recent and posts the start (the location popup closes before the chooser opens) |
| `projectRoot` | — | `projectRoot` (no git) |
| `modify` | `operation: list \| listBlocked \| add \| remove`, `projectDirectory`, `instanceId`, `setting`, `values?` | `entries?`, `blocked?`, `failure?: { failure, message }` (inside a task) |
| `networkFiles` | `projectDirectory`, `setting`, `agentSpec?` | both files (`path`, `exists`, `problem`, `notWritable`) and their canonical entries; the profile's merged entries (Hole 2.8.0+) |
| `editEntries` | `scope`, `projectDirectory`, `setting`, `values`, `remove` | — or the reason (a missing file is created first for an add) |
| `libraryFiles` | `projectDirectory`, `agentSpec?` | both files, the merged libraries with their origin, the profile's, the home directory |
| `editLibrary` | `scope`, `projectDirectory`, `edit: add \| change \| remove`, `hostPath`, `mountPath?`, `readWrite?` | — or the reason |
| `offerRestartOnClose` | `dialog`, `instanceId` | — (when the dialog closes, the code posts `offerRestart` to the tool window) |
| `pageState` / `savePageState` | `key` (`[a-z0-9/-]`) / `key`, `value` | a page's small memory across openings (`page/<key>`) |
| `copyFromSandbox` / `copyTooLarge` | `text`, `title` / `title` | — (the clipboard, and the window's status bar item `hole-clipboard`) |
| `pasteImage` | `instanceId`, `name` (`[0-9a-z-]`), `data` (PNG, base64) | `path` in the sandbox (`/tmp/hole-idea-paste/<name>.png`) |
| `cleanupFolders` | `instanceId`, `agent?` | `lastSession` (with `agent`: the hook's last event, read first), then `rm -rf` of the instance's paste and session folders |
| `sweepFolders` | — | — (folders of instances not in `hole list`, older than 10 minutes) |
| `pathStates` | `paths` (absolute; the first 200) | `states`: `file`, `directory` or null (missing, or the plugin may not look) |
| `sendNote` | `origin`, `instanceId`, `references: [{ file, firstLine?, lastLine? }]` (1–100, paths at most 8 KiB together; both lines or neither), `note` (at most 8 Ki UTF-16 units) | — (posted to the tool windows as the event `sendNote`, then `host::reveal_view("hole")`; a malformed or refused one is answered without quoting the note or the paths, and neither is ever logged) |

**Events** go from the code to the tool window: `{"hole": 1, "kind": "event", "type": "startSandbox" |
"favouritesChanged" | "offerRestart" | "showFavourites" | "noteRequested" | "sendNote", …}`. A dialog never talks to the tool window directly: it asks the code, which
posts the event. **A view message reaches the page of that view in every IDE window** (the host posts it without a
window), so:

- every page puts a random token into its request ids (`Channel.token`), and a reply for another page is ignored;
- the tool window passes its token to the dialogs it opens (`origin` in the dialog state); a start carries it, and
  only that tool window starts the sandbox. A dialog opened by a command uses the token of the tool window used last
  (`pageState("active-window")`, saved on focus); a start without any token is taken by every tool window — the one
  case where two IDE windows could both start;
- `favouritesChanged` is meant for every window; `offerRestart` names an instance only one window has;
- `showFavourites` (*Hole: Start Favourite…*) carries the token of the tool window used last, which opens its
  favourites popup. A page loaded by the command itself (the tool window was never shown) misses the event: the
  command also leaves `page/favourites-request` (`{ at }`), which a page reads once at start-up and takes when it is
  younger than 10 s;
- `noteRequested` (the intention and *Send to Hole…*, below) carries the root of the file's project (the invoking
  window's project for *Send to Hole…*), and only the tool window whose own
  project root (`projectRoot`) it is opens the dialog; for a file outside every open project it carries no root and
  the token of the tool window used last, like `showFavourites` (every tool window takes one without either); `sendNote` carries the token of the tool window that opened the dialog.

**Dialogs** (`[[contributes.dialogs]]`): `new-sandbox`, `edit-favourites`, `network`, `libraries`, `send-note`, all
modal. Each
is its own page (`web-src/<id>.html` → `src/dialogs/entries/<id>.tsx` → `src/dialogs/<Component>.tsx`) with its own
channel; the IDE draws the title bar (the manifest's `title`) and, on macOS, a Close button, so a page draws neither
(its context — project, agent, instance — is a muted line);
the code answers the view that asked (`lib.rs` passes the view to `post_view_message`). A dialog opens with the state
the opener stored (`openDialog`), so the stateless code never has to remember it; the state is deleted when the dialog
closes (the `closed` view event), because a config may hold agent arguments. `dialog/<id>` and `close-offer/<dialog>`
are one key per dialog for every IDE window: the same dialog open in two windows at once shares them (an opening drops
an offer an earlier opening left behind). The command *Hole: New Sandbox…* brings the tool window to the front and
opens `new-sandbox`; *Hole: Start Favourite…* brings it to the front and asks it for the favourites popup
(`showFavourites`).

**Popups** — the favourites popup (`+`, *More…*, *Hole: Start Favourite…*) and the location popup — are the tool
window page's own (`ui/ListPopup.tsx`), not IDE popup dialogs: a plugin's `popup = true` dialog always opens centred in
the IDE window at its manifest size, so it can neither sit under `+` nor fit its rows. `App.tsx` holds the one popup
open; it closes on Escape, a press outside it and when the window loses the focus, and gives the focus back to the
terminal.

**Storage** (`store.rs`, the `storage` capability): `favourites/global`, `favourites/project/<FNV-1a hash of the
project root>` (a key is at most 256 bytes), `recent-folders`, `dialog/<id>`, `close-offer/<dialog>`, `page/<key>`,
`consent/<agent>`, `notice/older-hole`. Values are the pages' JSON; the pages read them leniently (`favourites/model.ts`
`fromStored`), so a missing field gets the default of a fresh New Sandbox dialog.

**The home directory.** The component has no environment, and the `fs` API takes `~/` but never says where it
is. Hole tells: `hole settings get global` with `HOLE_SETTINGS_FILE` added empty (Hole treats empty as unset) prints
`<home>/.hole/settings.json` (`Hole::home`). When the user's environment sets `HOLE_SETTINGS_FILE`, the host refuses to
add it and the home stays unknown; a start from a `~` path is then refused (Hole gets the path
without a shell and would not expand it). It is asked only when a value needs it.

`prepareStart` runs inside `host::begin_task` with one 60 s runner: the probe, then `hole settings resolve` (Hole
2.8.0+, only when the project root is readable), then the instance ID and the arguments. Every refusal is shown to the
user by the code itself (a notification, Hole's message never logged); the error reply only tells the page that
nothing may start.

**The login shell's variables.** A PTY program gets only the IDE's own environment, not the login shell's variables an ordinary process gets
([platform](platform.md#pty-bridge)), and the IDE refuses a PTY variable its own environment has — which the code
cannot see. So the page lists its PTY's names once (`terminal/ptyEnvironment.ts`: `printenv` in a throwaway PTY
session `env-<n>`, before the first `prepareStart`; a successful listing is cached for the page's life since the
IDE's process environment does not change, a failed one is tried again at the next start; only the names are kept) and sends them as `inheritedEnv`. `prepareStart` runs `printenv` as a
process and answers the rest in `shellEnv` (`hole_core::environment`): without the terminal's own names and those the
IDE refuses as loader variables, values over 4 KiB skipped, at most 64 (`HOLE_*` first, then by name). A listing with
a multi-line value is read again name by name (`printenv NAME`), because macOS' `printenv` has no NUL-separated
output. Anything that fails (no grant, a listing that fails) gives an empty `shellEnv`: the start goes on as without
it; when the page's `printenv` gets a host error (its optional permission is off) the page notifies once. The page spawns `env` merged over `shellEnv`; a `pty-error` before any output of a start that carried `shellEnv`
spawns it once more without (`withoutShellEnv`, the same instance and folders), and the page sends no
`inheritedEnv` any more (`shellEnvRefused`; e.g. a project environment that removes an IDE variable would otherwise
double every spawn); only when that start prints something is the refusal notified (once per page), so a lasting
unrelated failure is reported as itself. A listing can miss names the PTY has (its tail lost, see
[platform](platform.md#pty-bridge); or a project environment removing an IDE variable, which the code's `printenv`
does not get), so before handing a non-empty `shellEnv` to the manager the page checks it against the IDE
(`acceptedEnvironment`): `printenv` spawned with those variables in a session `env-probe-<n>` — the IDE validates
them before anything runs, so one probe when all are accepted, else halves until each refused name is found. Refused
names are left out and sent as part of `inheritedEnv` from then on (the code fills their slots with others); names
once accepted are not probed again; an unanswered probe leaves the variables unchecked. Values are
never logged and live only in the reply and the spawn request. A listing that is ambiguous (a line that is no
assignment, or a name twice) is read name by name; a name that cannot be read is left out.
`printenv`, not `env -0`: a `process:env` grant would let the plugin run any program unpinned. Why not the IntelliJ
plugin's `$SHELL -l -i`: [ADR](../adr/2026-12-09-plugin-adds-the-login-shell-variables-a-pty-lacks.md).

**Session tracking** splits the IntelliJ start (one background thread with blocking questions) at its questions,
because a call may not wait for the user: `sessionOffer` (probe, `resolve`, `tracked_home`, the consent, the
sessions) → the page asks (consent, session popup) → `prepareStart` with `tracking`, which decides everything again
from fresh facts (the consent may have changed, the user may have edited the settings meanwhile): `tracked_home`,
`resume_id`, the hook folder. The resume ID of a restart is decided in that call: a running attempt's folder still
exists, so the code reads its last event (`runningInstance`); an ended attempt's was read by `cleanupFolders` and the
page carries it (`exitedSession`, otherwise the session the attempt was started to resume, and `exitedResumeFailed`
when it resumed one and ended by itself with an error before its hook reported). The folder is world-writable
(`-m 777`, under the owner-only plugin directory) and `events.jsonl` is left to the hook to create, so a container
user with another UID can append; the plugin writes only `claude-settings.json` (owner-only, readable by a container
that maps the owner's UID, as Hole does on Linux, and through the VM's file sharing on macOS). The agent's files are read
through the host one by one; 10 s before the end of the call's budget the rest counts as missing (`HostFiles`), so a
project with many large transcripts lists fewer sessions instead of crashing the instance.

**Send a selection to the agent.** The intention is a code action of the `notes` module, declared for every language.
The host asks for code actions on every caret move in every editor with the whole document, drops an answer later than
50 ms and traps the instance at 500 ms (which ends every sandbox, see [platform](platform.md#plugin-model)), so
`code_actions` makes no host call and never reads the text: for a non-empty selection it returns one action (no
`kind`, lazy: `data` holds the reference). It is offered whether a sandbox runs or not, because the code knows no
sandboxes and cannot ask a page within the call; the tool window decides in the dialog (no running agent tab: nothing
to choose, *Send* disabled). Resolving the picked action posts `noteRequested` with `host::project_of(file)`'s root and `page/active-window`:
a provider call has no window the plugin could name or reveal a view in (the host keeps the editor's window only for
prompts), and the project is the one trace of it — an IDE window holds one project.

```
editor ─ code_actions ───────► notes.rs: one lazy action with the reference
picked ─ resolve_code_action ► event noteRequested { projectRoot, origin: active window } to "hole"; Err(Cancelled)
tool window of projectRoot ──► openDialog("send-note", { origin, references, targets (may be empty), selected })
dialog ─ Send ───────────────► request sendNote → event sendNote, reveal_view("hole")
tool window (token = origin) ► checks → paste → 50 ms → re-check → "\r" → select the tab
```

The hop through the tool window is needed because `resolve_code_action` runs without a window (only `pick`,
`pick_many`, `input` and `confirm` may ask there; `reveal_view` fails), while `post_view_message` needs none. A reveal
from a page's message opens in that page's window. The page composes what is typed (`session/note.ts`): the reference
relative to the tab's project directory, the note under it, control characters but LF and TAB removed (an ESC could
end the bracketed paste early), wrapped in one bracketed paste. It types only into a running agent tab whose program
asked for bracketed paste, and sends the Enter only when the tab still runs the same instance after the pause.

**Send files to the agent.** *Send to Hole…* (command `send-files`, `projectView.context`, `editorTab.context` and `editor.context` menus) reads
`ctx.selected_paths()` (empty in the editor's menu: then `ctx.editor()`'s path and first selection, read with the
optional `editor.read`), marks folders with a trailing `/` (`hostfs::stat`), refuses more than `REFERENCES_MAX` paths
or `REFERENCES_MAX_BYTES` (`hole_core::note`; a notification, no dialog), reveals the tool window of the invoking
window and posts the same `noteRequested` with the invoking project's root and references without lines. From there
the flow is the selection's; `referencesText` puts one `@` mention per line (a cleaned path cannot hold a line break); `referenceText` writes
`@path[:first[-last]]` like the IDE's `mentionOf`, for selections too. A tool
window page loaded by that reveal misses the event, deliberately: it has no sandbox yet.

## The page (`web-src/src`)

| Module | What |
|---|---|
| `protocol.ts` | the message types (mirror of `protocol.rs`), `SandboxConfig` defaults |
| `host/channel.ts` | the one channel to the IDE: requests with ids and timeouts (a late reply is dropped), the `pty-*` messages |
| `host/runtime.ts` | wiring: channel, PTY client, poller, session manager |
| `terminal/ptyEnvironment.ts` | the variable names a PTY program gets (`printenv` once in a PTY) |
| `terminal/ptyClient.ts` | the PTY bridge: spawn within the host's limits, ack every chunk on receipt, paced input, a `pty-kill` after any `pty-error` |
| `terminal/xtermTerminals.ts` | one xterm.js terminal per tab (fit, Unicode 11, IDE theme, the OSC 52 handler, the link provider, the OSC 8 link handler, the `paste` listener, the custom key handler, the search addon behind `find` / `clearSearch` / `onSearchResults`, `onScreenChange` for the find bar's alternate-screen note); the only module the tests do not cover |
| `terminal/keys.ts`, `terminal/searchColors.ts` | the keys mapped before xterm.js (Shift+Enter, the macOS ⌘ / ⌥ line keys, ⌘F); the find highlights as `#rrggbb` mixed from the frame's colours |
| `terminal/osc52.ts`, `terminal/pathLinks.ts`, `terminal/urlLinks.ts`, `terminal/imagePaste.ts` | OSC 52 payloads; path candidates with the wrapped-path joining (a port of the IntelliJ `SandboxPathFilter`); web URLs; the pasted image and what is typed |
| `session/poller.ts` | one `list` per round for all tabs, 1 s while an instance is unseen or starting, 10 s otherwise, never overlapping |
| `session/manager.ts` | the tabs and their lifecycle (below), selection with `TabHistory` |
| `session/presentation.ts` | tab title, tooltip, restart question |
| `session/panes.ts` | the panes (dragged with pointer events, `App.tsx` `press`, `ui/paneDrag.ts` `dropTargetAt`: an HTML drag can be picked up in the web view but is never dropped): a tree of splits (with their sizes) whose leaves hold tab ids; where a new tab opens, split, unsplit, moves by drag and drop, the neighbour shown after a close. `App.tsx` keeps one per tool window, syncs it with the manager's tabs on every render and draws it (called as a function, not as a component defined inside `App`, which would remount every render). A change of the tree's shape does create new pane elements: the terminals are attached again and the selected one gets the focus back; a `+` clicked decides only the next start (forgotten after a start without a tab, a tab selected by the user, or 10 minutes) |
| `session/tracking.ts`, `ui/SessionPrompts.tsx` | the questions of a tracked start (`SessionChooser`: consent, session popup, the older-Hole notice; the popup opens at once for an agent whose last offer listed sessions), the popup's rows and relative times; drawn over the tool window in a root of their own |
| `session/note.ts`, `session/noteDelivery.ts` | the selection or files sent to an agent: reference text, cleaning, the targets and the preselection; the dialog's opening and the delivery into the PTY |
| `session/staged.ts`, `session/header.ts` | the pill changes waiting for a restart; what the header shows (`headerModel`) |
| `App.tsx`, `ui/` | the tab strip (`TabButton`, `TabMenu`), the header, the empty state (`EmptyState`), the questions (`QuestionBox`, `Information`), the list popups (`ListPopup`, `FavouritesPopup`, `LocationsPopup`), the drop target of a dragged tab (`paneDrag.ts`), the find bar (`FindBar`, drawn beside a tab's `.terminal`, whose children xterm.js owns; the effect in `App.tsx` that refocuses the terminal after a render gives the focus to the bar's field instead when the bar was just opened, or held it before a layout change re-created it); DOM only, decisions come from the modules above. `App.tsx` holds the tool window's state, layout and open popup |
| `ui/kit.css`, `ui/icons.tsx`, `ui/expui/` | the controls of every page after OpenIDEA's own (see [guidelines — page styles](guidelines.md#page-styles)); the toolbar icons (`Icon`) |
| `favourites/` | favourites and their storage form, the empty-state lines, the location rows, the recent folders (`model.ts`); form validation (`form.ts`); starting a favourite (`start.ts`) |
| `host/client.ts` | typed requests shared by the tool window and the dialogs |
| `dialogs/` | the dialog pages: New Sandbox, Edit Favourites, Network, Libraries, Send to Agent; `entries/` holds the one-line page entries (`<id>.tsx`, mounted with `page.tsx`), apart from the components |
| `network/`, `libraries/` | the rows and texts of the Network and Libraries dialogs |

**A tab's lifecycle** (`SessionManager`):

- **Start:** at most 8 live sessions (the IDE's limit) → the session questions (`chooseSession`; Esc in the popup
  starts nothing) → `prepareStart` (with the PTY's variable names, see *The login shell's variables* under
  [`hole-plugin`](#hole-plugin--the-component)) → only then a tab opens, the program is spawned
  in a new PTY session (`t<tab>-<attempt>`, never reused) and the instance subscribes to the poller. A refused start
  opens no tab.
- **Status:** `hole list` moves `starting` → `running` → `stopping`. Once an instance was seen, a successful poll that
  no longer lists it starts a 5 s grace; without a `pty-exit` by then the tab ends as *Exited* without a code (the IDE
  ended the session without telling the page) and its session is killed. A failed poll tells nothing.
- **End:** `pty-exit 0` closes the tab; another code (or `null`) leaves it *Exited*. Hole's refusal of the instance ID
  (in use, or leftovers) in the first 16 KiB of output is retried once with a new ID. A `pty-error` ends the attempt.
- **Close:** `pty-kill` and the tab goes at once; nothing of that session reaches the tab any more (every handler
  checks the session id).
- **Restart** (running after the question, or exited; an exited tab needs a free session slot): `prepareStart` first;
  when refused, a running sandbox runs on and an exited tab keeps its exit code. When prepared: kill the old session,
  wait 200 ms (the IDE releases the slot after its kill call) and spawn the new instance in the same tab; the
  terminal is cleared once the new program is spawned (an unspawnable relaunch keeps the old output and exit code).
  A program that ends while the restart is prepared does not end the tab — unless the restart is then refused: an exit
  with 0 closes the tab, another one leaves it *Exited*. A close during the preparation wins and nothing is spawned.
- **One operation at a time:** every step that awaits something (start, instance-ID retry, restart, the pause before
  a respawn) checks afterwards that the tab is open and no other operation began; a restart is refused while a retry
  or a respawn is under way, and a spawn always ends the tab's previous session first.
- **Input** is sent in chunks of 4 Ki every 100 ms, never splitting a surrogate pair. There is no ack for input: a
  paste of more than 64 Ki into a program that does not read ends the session (the IDE's limit).

## Testing seams

- `hole-core` tests run the real clients against `tests/fake-hole/hole` through `testing::StdCliRunner`, which gives
  the process exactly the fake's environment (`env_clear`), maps `hole` to the installed script and retries the
  `ETXTBSY` Linux reports when another test thread forked while a script was being copied.
- `hole-plugin` tests use the SDK's `MockHost` for the host calls; the router runs against the fake `hole` through
  the same `StdCliRunner` (the `testing` feature of `hole-core`). The mock's `host::start` does not run anything (its
  program prints `started: <program>` and ends with 0), so `HostCliRunner` tests cover the plumbing, not Hole.
- The opt-in `real_hole` test runs the clients against an installed Hole (see [development](development.md#tests)).
- Page tests (vitest, jsdom) drive the session manager with a fake PTY, fake terminals and the real poller on fake
  timers, the PTY client and the channel with a fake IDE bridge, and the UI with fakes of both; xterm.js itself is not
  run (jsdom cannot lay it out).
