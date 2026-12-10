# OpenIDEA platform

The OpenIDEA facts the plugin's design depends on. They were read in OpenIDEA's source at tag `v0.1.58` (plugin API
1.21; paths below are relative to `$OSS_PROJECT_PATH/openidea`) and measured by the [spike](#spike) on 2026-12-08.
When a newer OpenIDEA changes one of them, update this document and the code together.

## Plugin model

- **Code:** a WebAssembly component (Rust → `wasm32-wasip2`, WASI p2) run by wasmtime. Each plugin has its own store:
  no preopened directories, no environment, no network, no inherited stdio — only clocks, randomness and the host
  functions its capabilities allow.
- **Activation and reclaim:** the code is instantiated on its first event (`on-view:hole` here) — and, because the
  plugin provides code actions, on the first provider call of any editor (every provider call activates). An instance unused
  for **5 minutes is reclaimed**: its memory is lost; storage and files survive. Keep nothing in memory that cannot
  be rebuilt.
- **One thread, queued calls:** a plugin runs one call at a time; every message waits for the previous call.
- **Call budgets:** 5 s of wall clock for commands, activation and messages, 60 s inside `host::begin_task`; a fuel
  budget of about 5·10⁹ instructions per call; 256 MiB of linear memory. A call that exceeds a limit crashes the
  instance; three crashes in a row mark the plugin *Failed* until it is reloaded.
- **Blocking prompts do not count against the 5 s:** `confirm`, `pick` and `pick_directory` answered after 9–23 s
  returned normally (spike item 5).
- **Code actions** (`[[contributes.providers]] kinds = ["code-actions"]`, here for `"*"`, no capability needed) are
  asked for on every caret move in every editor, with the whole document copied in; an answer later than 50 ms is
  dropped (harmless) and a call past 500 ms traps the instance, which resets every PTY of the page. A provider call
  waits behind the page's requests like any other call, so while a long call runs (`hole list`, `prepareStart`) the
  answer is dropped and the action is missing. An action with `data` and no edits is resolved when picked, with the
  command budget but **without a window**: only `pick`, `pick_many`, `input` and `confirm` may ask, `reveal_view`
  fails (the host keeps the editor's window only for those prompts), `post_view_message`, storage and
  `host::project_of(path)` (the deepest open project holding a path) work; `Error::Cancelled` ends it silently. The bulb lights only for actions
  without a kind or of kind `quickassist`, `quickfix*` or `refactor*`, and not in read-only documents (`⌥↵` still lists
  them); a kind-less action stays out of every `only=[…]` query (quick fixes, *Refactor This*, actions on save). The
  Git diff viewer has no plugin entries: its context menu and a command's editor context are the text editor's only.
- **`on-schedule` is at least 60 s**, so any faster timer (the `hole list` poll) lives in the page.

## Web views and dialogs

- **The tool window is a web page** (`[[contributes.views]] web = "web/index.html"`) in an
  `<iframe sandbox="allow-scripts">` with an opaque origin: no network, no cookies or storage, no IDE API, only the
  package's own files by relative URL (Vite `base: "./"`). `header = "none"` lets the page draw its own top bar
  (corner insets in `--openidea-corner-inset-width/-height`).
- **No UI toolkit:** the IDE gives the frame only the theme — `data-theme` and 20 `--openidea-*` colour variables
  plus three font variables (`FRAME_THEME_TOKENS` in OpenIDEA's `src/features/plugins/views/frame.ts`); no
  stylesheet, no components, no icons, no compact-mode flag, and not the bundled Inter font. Buttons, inputs, tabs,
  popups and tables are the page's own; OpenIDEA's own controls (`src/ui`, `DESIGN.md`, Apache-2.0) use internal
  tokens a frame does not get (hover wash, control edge, tab and popup colours), so the page derives them (see
  [guidelines — page styles](guidelines.md#page-styles)).
- **Messages:** `openidea.postMessage` / `onMessage` in the page, `ViewEvent::Message` / `host::post_view_message`
  in the code. The same channel carries the host's own protocols keyed by `op` (`pty-*`, `open-log-tab`, …).
- **Dialogs** (`[[contributes.dialogs]]`, API 1.18) are web pages in a modal IDE dialog; `popup = true` (API 1.21)
  makes a lightweight popup **centred** in the window (not anchored to a widget) that closes on a click outside.
  The code opens one with `host::reveal_view(id)`; it works from a web-view message (spike item 5). The size is the
  manifest's (then the user's); the page cannot resize, move or anchor it (`openidea.dialog` has only `close()`).
  The `title` is required and not empty; a popup shows it as its header. **On macOS a dialog without footer buttons
  gets a Close button from the host** (OpenIDEA's `Dialog`; plugin dialogs never have footer buttons), elsewhere the
  title bar's ×; Escape closes everywhere. The plugin uses no popup dialog: its popups are the page's own.
- **Dialogs stack:** a popup can be revealed from an open modal dialog and a dialog from an open popup; both stay
  open, and Escape closes the top one (item 11).
- **Hiding the tool window keeps the page** and its PTYs; **moving it to another side reloads the page** and ends
  every PTY (item 6).
- **Escape** in a focused terminal reaches the page and does not leave the tool window (item 4).

### Messages

A plugin message of 4 Mi UTF-16 units arrives whole in both directions, page → code and code → page, in a few
milliseconds (item 10). No cap was found up to 4 Mi; the documented 2 Mi limit applies to the PTY bridge's messages.
A pasted image of a few MiB fits one message.

## PTY bridge

A web page can own interactive PTYs (API 1.3): `pty-spawn {sessionId, program, args, env, cols, rows}`,
`pty-input`, `pty-resize`, `pty-kill`, `pty-ack`; the host answers `pty-data {data, sequence}`, `pty-exit {exitCode}`
and `pty-error {error}` (`src/features/plugins/views/ptyBridge.ts`).

- **The program** needs a `process:<program>` grant and runs as the approved file, never a fresh `PATH` lookup. The
  working directory is always the window's trusted project root; the project path stays an argument.
- **Environment:** `env` only adds variables; a name the IDE's own process environment has is refused, and so is
  one that changes what a program loads (`LD_*`, `DYLD_*`, `NODE_OPTIONS`, …, since after `v0.1.58`; `is_loader_env`
  in `crates/ide-host/src/plugins/execution.rs`); one refused name refuses the whole spawn. The limits (`pty_options` in
  `crates/ide-host/src/plugins/web.rs`): at most 64 variables, a name of 1–256 bytes without `=` or NUL, a value of at
  most 4 096 bytes without NUL. The host sets `TERM=xterm-256color`, `COLORTERM`, `TERM_PROGRAM`,
  `TERM_PROGRAM_VERSION` (and `LANG` when missing) itself (`terminal_env` in `crates/ide-terminal`), so the plugin
  adds no `TERM`: an IDE launched from a shell has `TERM`, and adding it refused every start (item 7).
- **A PTY program does not get the login shell's variables.** A process started through the process API does
  (`ide_core::process::prepare` → `host_env` adds the variables of `$SHELL -ilc` the IDE process lacks), but a PTY
  program gets only the IDE's own environment (`ide-terminal`, `spawn_impl` → `spawnable_host_vars_in`). On macOS an
  IDE launched from the Dock takes only `PATH` from the shell, so everything the rc files export is missing — Hole
  printed `undefined environment variable '$PROJECT_PATH', leaving unexpanded`. *File › Reload Environment* puts
  them into the IDE's overlay, which PTY programs do get, until the IDE restarts. Seen at `v0.1.58` and on `main`;
  whether it is intended is not known. The plugin adds them itself (see *The login shell's variables* in [architecture](architecture.md#hole-plugin--the-component)).
- **At most 8 sessions per plugin per window**, pending spawns included; 256 arguments of 4 KiB; 64 added variables.
  A killed session frees its slot once the host's kill call returns (the process gets its hangup at once; the kill
  1.5 s later runs on its own), so a spawn right after a kill may still be refused at 8.
- **Errors are localised and do not always end the session:** an invalid request leaves it running, the output and
  input limits and a failed write end it. The page never branches on the text and ends the session on any error.
- **Input:** more than 64 Ki UTF-16 units of input the program has not taken yet end the session; there is no ack.
- **Keys:** a key with Ctrl, Cmd or Alt (except the editing keys A, C, V, X, Z, Y) and F-keys go to the IDE after the
  page's handlers, unless a handler called `preventDefault` — xterm.js does for the keys it handles
  (`src/features/plugins/views/frame-bridge.js`). So the page keeps ⌘F, ⌘← / ⌘→ / ⌘⌫ and ⌥← / ⌥→ / ⌥⌫ from the IDE
  (and the find bar its own keys) by calling `preventDefault`. The terminal's custom key handler also returns
  `false` for them and for Shift+Enter on every phase of the key, so xterm.js does not send its own sequence: xterm.js
  6.0 sends `\r` for Shift+Enter and nothing for ⌘← / ⌘→, and has no kitty keyboard protocol through which a program
  could ask for more.
- **`pty-kill`** sends a hangup to the process group and a kill 1.5 s later. **The page gets no `pty-exit` for a
  killed session**: the bridge drops the session at once (`stop`). A `hole start` killed this way is torn down by
  Hole in about 2 s (`stopping`, then gone from `hole list`, item 1).
- **A normal exit is reported** with `pty-exit {exitCode}` after the remaining output (item 9: `exit` → `0`) — the
  output the bridge has by then. The output reaches the bridge through the spawn's Tauri `Channel`, the exit as a
  separate `terminalExited` event (`src/features/plugins/views/ptyBackend.ts`), so an exit can overtake the last
  output chunk, which the bridge then drops (read from source, not measured). A PTY's environment is sorted by name
  (portable-pty's `CommandBuilder` keeps it in a `BTreeMap`), so a `printenv` listing cut this way loses its
  alphabetical tail: `_`-prefixed names such as `__MISE*`, then lower-case ones.
- **Output flow:** the bridge queues everything the program writes and hands the page one chunk at a time, the next
  after the page's `pty-ack`. It never slows the program down: when more than **256 Ki UTF-16 units** are queued it
  ends the session with `pty-error: PTY output limit exceeded`. The drain rate is one chunk per page round trip, so
  acknowledging on receipt does not prevent it: `seq 1 6000000` ended after ~20 000 lines, while `ls -laR /usr`,
  an image build and an agent ran fine (item 2). Accepted as a known limitation.
- **Resets without notice:** every PTY of the page ends, with nothing sent to the page, when the plugin's path,
  version, enabled flag, **status** or capabilities change, when the window switches project, or when the frame
  unmounts or reloads (`src/features/plugins/views/WebView.tsx`, `pluginKey` → `resetPtys`). The status changes on
  an **idle reclaim** (*Active* → *Inactive*, `crates/ide-host/src/plugins/mod.rs`, `reclaim`), on a **crash** of the
  instance — a panic, a trap or an exceeded call budget (`reap`, the same transition) — and on the next activation. Measured: with no call to the code, a running shell died exactly 5 minutes after the last call; with a
  call every 60 s it kept running (item 12).

**Consequences for the plugin:** a crash of the code ends every sandbox, so the code never panics on input and runs
anything that may take long inside `host::begin_task`; while any PTY lives, the page calls the code at least every few minutes (the
`hole list` poll every 1–10 s does); it calls the code before its first `pty-spawn`, so activation happens before
any PTY exists; and it learns that a session ended from its own `pty-kill`, a `pty-exit`, or the instance
disappearing from `hole list` — never from `pty-exit` alone.

## Capabilities

- The user grants every capability at installation (or when a new version asks for more); optional ones can be
  refused and revoked later. A gated call without its capability returns `Error::Denied("<capability>")`.
- **A new capability switches the plugin off until the user allows it** (also for a linked folder): its
  contributions — the *Hole* tool window — disappear, and *Settings › Plugins* shows it as *Needs permission* with
  *Review Permissions…* (`crates/ide-host/src/plugins/mod.rs`, `NeedsConsent`). Add the capabilities a change needs
  in one manifest change. **A new optional capability is asked only by the install page:** installing or updating
  from a package shows the page while any capability, optional ones included, is neither granted nor declined
  (`install_preview`, `needs_consent`), and each optional one can be switched on or off there. A **linked folder**
  stops only for new required ones (`crates/ide-extension/src/ledger.rs`, `decide`): a new optional one stays off
  without a word until switched on in *Settings › Plugins › Hole › Permissions* (developer's test with
  `process:printenv`, 2026-12-09). There is no API to ask for a capability at run time (only `net:ask`).
- `[capabilities.reasons]` (API 1.19): *Settings › Plugins › <plugin> › Permissions* shows the IDE's description and
  below it *The plugin says:* with the plugin's sentence (item 8).
- **`process:<program>`** resolves the program on the login shell's `PATH` and pins its content hash; a replaced
  binary (after `hole update`) is refused until the user approves it again. The permissions page shows the resolved
  path, a scope and *Choose executable…* / *Reset executable*. **A grant for a program that does not exist is still
  shown as granted, with no path** (`process:xdg-open` on macOS, item 8): running it fails, so the plugin treats that
  failure like a missing grant.
- `openidea-plugin check` accepts the manifest with all capabilities the plugin plans to ask for: `process:hole`,
  `project.read`, `storage` (required); `process:git`, `process:printenv`, `process:open`, `process:xdg-open`, `process:mkdir`,
  `process:rm`, `project.write`, `editor.read`, `editor.write`, `fs.read:~/.hole`, `fs.write:~/.hole`,
  `fs.read:~/.claude`, `fs.read:~/.codex`, `clipboard` (optional).

## Files

- **`fs::plugin_dir()`** is the plugin's private directory (owner-only), readable and writable without any `fs.*`
  grant, kept across reclaim, reload and restart, removed on uninstall. On macOS it is
  `~/Library/Application Support/ai.l0ng.openidea/plugins/.data/<plugin id>/files` — **with a space**.
- **The `fs` API cannot create a directory or delete anything.** `mkdir -p` through `process:mkdir` creates a folder
  there in tens of milliseconds and `rm -rf` through `process:rm` removes it (item 9).
- **A folder there works as `hole start --library "<dir>:/tmp/…"`**, passed as one argument despite the space: a file
  written into it was readable inside the sandbox (item 9).
- Files outside the open projects need static `fs.read:<dir>` / `fs.write:<dir>` grants; writes are atomic and
  refused while an editor holds unsaved changes. `editor::open` takes project files only, and `host::open_url` only
  `http(s)`; a file outside the project is opened with the system's opener under a `process:` grant.

## Clipboard

- **Image paste:** ⌘V in the focused terminal fires the page's DOM `paste` event with the image as a file item
  (`image/png`, item 3). `navigator.clipboard.read()` from a button is refused (`NotAllowedError`), even with the
  `clipboard` capability.
- Writing to the clipboard (`host::copy_to_clipboard`) needs the `clipboard` capability.

## Not available

- Non-modal plugin windows (Network and Libraries are modal dialogs).
- Popups anchored to a widget (plugin popups open centred, at a fixed size): the page draws its own.
- Opening files outside the project in the IDE editor; deleting files through the `fs` API.
- Tabs of a tool window created at run time (the page draws its own); split panes for plugin views.
- HTML drag and drop in a plugin's web view: a `draggable` element can be picked up, but nothing in the page accepts
  the drop (seen in the Hole tool window on a macOS host, OpenIDEA 0.1.58). Dragging is done with pointer events.
- Backpressure on PTY output, and a notification when the host ends a PTY on its own.

## Spike

The spike was a throw-away plugin package with a test page (xterm.js terminal, buttons for each question, an
on-screen log) and minimal code answering its probes. It ran on 2026-12-08 on a macOS host with OpenIDEA 0.1.58 and
Hole 2.8.0; the decision was *go*.

| # | Question | Result |
|---|---|---|
| 1 | `pty-spawn` of `hole start` from the bottom web view; resize; `pty-kill` and teardown | **go.** The agent ran and redrew on resize. After `pty-kill` (10:41:42.4) the page got no message; `hole list` showed the instance `stopping` at 10:41:43.5 and gone at 10:41:44.2. |
| 2 | Does acknowledging on receipt keep a burst under the output limit? | **No — accepted limitation.** `seq 1 6000000` in a debug shell ended at line ~20 318 with *PTY output limit exceeded* and the sandbox died. `ls -laR /usr` ran to the prompt. IDE web process before the test: ~401 MB. |
| 3 | Does the DOM `paste` event deliver an image? | **go.** `paste event: types ["Files"], items file:image/png (81504 bytes)`. `navigator.clipboard.read()`: `NotAllowedError`. |
| 4 | Does Escape in the focused terminal stay with the page? | **go.** 3 × 3 presses reached xterm.js (9 of 9); no blur, the tool window stayed open. |
| 5 | Can a web-view message call `reveal`, `pick`, `confirm`, `notify`, `pick_directory`? | **go.** All worked; `confirm` answered after 9 147 ms, `pick` after 10 219 ms (label and grey description), `pick_directory` after 22 717 ms (native dialog), no crash. A declared command gave the same (`confirm` after 9 269 ms). |
| 6 | Do PTYs survive hiding / moving the tool window? | **Hide: yes** (same page, the shell answered). **Move: no** — the page reloaded and its PTYs ended. |
| 7 | Is `TERM` already in the PTY environment? | **Yes**, the host sets it (read from source, `terminal_env`). The spike's `env {TERM: "xterm-256color"}` was accepted only because the IDE's own environment had no `TERM` then; an IDE launched from a shell has it and refuses the spawn. |
| 8 | Does `openidea-plugin check` accept the planned capabilities? | **go.** All 16 accepted; reasons shown under *The plugin says:*; `process:xdg-open` on macOS granted with no resolved path. |
| 9 | Does a `plugin_dir()` folder made with `process:mkdir` work as `--library <dir>:/tmp/hole-idea-paste`? | **go.** Created in 37 ms (path with a space), mounted, marker file read in the sandbox; `exit` → `pty-exit 0`; `rm -rf` → status 0. |
| 10 | How large can a plugin message be? | **go.** 256 Ki to 4 Mi arrived whole both ways in 0–16 ms of code time. |
| 11 | Can a dialog be revealed while another plugin dialog is open? | **Yes, both ways**; Escape closes the top one. |
| 12 | Does an idle reclaim kill the page's PTYs? | **Yes — mitigated.** With no call, a shell died 5 minutes after the last call (11:45:11 → 11:50:10), silently; with a call every 60 s it kept running. Found when the first run of item 1 died mid-build 5 minutes after the page's only call. |
