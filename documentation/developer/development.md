# Development environment

## Prerequisites

The pinned versions live in `scripts/versions.env` (`RUST_VERSION`, `NODE_VERSION`, `PNPM_VERSION`,
`OPENIDEA_TAG`); they follow OpenIDEA's own `mise.toml` at the tag the plugin builds against.

- **Rust** through [rustup](https://rustup.rs). `rust-toolchain.toml` selects the pinned version with `rustfmt`,
  `clippy` and the `wasm32-wasip2` target; rustup installs it on the first `cargo` call.
- **Node.js** and **pnpm** at the pinned versions (official installers, mise or nvm).
- **`openidea-plugin`** (OpenIDEA's plugin tool: `check`, `pack`, `link`) for building a checked package:
  `cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.58 ide-host --bin openidea-plugin`.
  Without it `scripts/build.sh` builds but skips the check; Linux x64 can use the prebuilt
  `openidea-plugin-linux-x86_64.gz` of the OpenIDEA release instead.
- **`OSS_PROJECT_PATH`** set to the directory holding this repository and its siblings
  `jetbrains-ide-hole-plugin`, `openidea` and `hole` (the sibling plugin and the sources the documentation points
  to).
- **OS:** macOS or Linux.
- **Hole** 2.6.0 or newer and a container runtime — only for trying the plugin in OpenIDEA and for the opt-in
  real-binary test. The regular tests need neither.

With [mise](https://mise.jdx.dev), `mise install` in the repository installs Node.js, pnpm and `openidea-plugin`
(built from the OpenIDEA repository at `OPENIDEA_TAG`, which takes a few minutes the first time) from `mise.toml` and
Rust from `rust-toolchain.toml` (run `mise trust` once). `mise.toml` also has tasks for the commands below
(`mise tasks` lists them); they only call `scripts/`, which CI and the sandbox image use without mise.

`scripts/bootstrap.sh` (`mise run setup`) checks all of this on a host machine, adds what rustup, pnpm and cargo can
add on their own (toolchain, target, `pnpm install` in `web-src/`, `openidea-plugin`) and says how to install the
rest. It is idempotent and prints what it changed.

### Developing inside a Hole sandbox

`.hole/settings.json` prepares a sandbox started with `hole start claude .` in this repository:

- the three sibling checkouts are mounted at their own host paths, through `$OSS_PROJECT_PATH` — set it in the shell
  that runs `hole start` (a missing sibling is skipped with a warning); `jetbrains-ide-hole-plugin` and `hole` are
  read-write, `openidea` is read-only; the `twin` profile (`hole start claude:twin .`) adds what building the IntelliJ
  plugin needs (see [guidelines — sibling plugin](guidelines.md#sibling-plugin));
- `.hole/setup.d/*.sh` bake Rust, Node.js, pnpm, `openidea-plugin` and the SDK's git checkout into the image (the
  image build has the host's network; the scripts repeat the pinned versions, `scripts/check-versions.sh` compares
  them with `scripts/versions.env`);
- the network allows crates.io, `github.com` (the SDK's git dependency) and the npm registry. When a build fails to
  download something, add the host there rather than starting the sandbox with `-u`.

The first start asks you to trust the project settings (libraries, setup hooks, network). Changing a setup script
rebuilds the image at the next start.

Inside the sandbox pnpm keeps its store in `.pnpm-store/` at the repository root (the repository is a separate
mount). `web-src/pnpm-workspace.yaml` makes pnpm install the native bindings (rolldown, lightningcss) for Linux and
macOS on x64 and arm64, so the same `web-src/node_modules` builds in the sandbox and on the host.

## Commands

```bash
cargo test                      # Rust tests, native (LC_ALL=C.UTF-8 when the locale is not UTF-8)
cargo clippy --all-targets -- -D warnings
cargo fmt --all
pnpm -C web-src install
pnpm -C web-src test            # page tests: vitest + jsdom
pnpm -C web-src lint            # TypeScript type check
scripts/build.sh                # page -> web/, component -> dist/plugin.wasm, `openidea-plugin check .`
scripts/package.sh 1.2.3        # build/lukashornych.hole-1.2.3.oiplugin (see build-and-release.md)
scripts/generate-adr-index.sh   # regenerate the ADR index (--check only verifies it)
scripts/check-versions.sh       # pinned versions repeated in .hole/setup.d, mise.toml and rust-toolchain.toml
scripts/dev-ide.sh              # host only: a separate debug OpenIDEA with this plugin linked (mise run ide)
```

## Tests

### The fake `hole` script

Tests that involve Hole run against `tests/fake-hole/hole`, a POSIX shell script copied from the IntelliJ plugin that
implements just enough of Hole 2.6.0: `start`, `list [--json] [--no-gc] [id]`, `settings get|create`, `modify` and
`version`, plus Hole 2.8.0's `settings resolve`. Its state lives in `$FAKE_HOLE_STATE_DIR`, and its behaviour is
switched by `FAKE_HOLE_*` environment variables — the full list is in the script's header; read it before writing a
test. Run it with `sh tests/fake-hole/hole …` (it is not executable in git).

`hole-core` defines a `CliRunner` trait; its tests run the real clients through `testing::StdCliRunner`
(`std::process::Command`) against the fake script, so the real parsing and exit-code handling run end to end without
Docker. **Prefer such integration tests over mocks.** The harness is `testing::FakeHole` in `hole-core` (native only;
`hole-plugin`'s tests get it through the `testing` feature):

```rust
let hole = FakeHole::install();               // script copied into a temporary directory, made executable
hole.put_instance("k3x9a2", "running");       // a running sandbox in its state directory
hole.set_env("FAKE_HOLE_VERSION", "hole 2.8.0");
let instances = Hole::new(&hole.runner()).list(None)?;   // runs with exactly the fake's environment
assert_eq!(hole.calls(), vec!["list --json --no-gc"]);
```

`hole-plugin` tests use the SDK's `MockHost` for host calls (`.with_capabilities(&["process:hole"])` grants what a
test needs) and run the router against the fake `hole` through `StdCliRunner`. The mock's `host::start` runs
nothing, so the host runner is tested only for its plumbing.

### The opt-in real-Hole test

`real_hole` (ignored by default) runs the probe, `hole list --json --no-gc`, `hole settings get` and, with Hole 2.8.0
or newer, `hole settings resolve` against an installed Hole; it changes nothing but needs a container engine:

```bash
HOLE_REAL_BINARY=$(command -v hole) cargo test -p hole-core -- --ignored real_hole
```

Run it when the plugin starts using a new Hole command or option. It cannot run inside a Hole sandbox (no `hole`
there).

### Page tests

`pnpm -C web-src test` runs vitest with jsdom: state machines, models, parsers and the protocol fixtures. xterm.js
itself is not tested; handlers on top of it are tested on recorded escape sequences.

### Test data

Test data must be anonymised: no real user paths, user names or customer project names. Use generic values such as
`/home/user/project`. The samples in `tests/samples/` are copied from the IntelliJ plugin and synthetic.

## Trying the plugin in OpenIDEA

OpenIDEA runs on the host; a sandbox cannot reach it. Build in the repository (`scripts/build.sh`; `dist/` and
`web/` are platform-independent, so a build made in the sandbox works on the host), then link the folder once:

- with the tool: `openidea-plugin link "$OSS_PROJECT_PATH/openidea-hole-plugin"`;
- without it: add the folder's absolute path to the `paths` array of `links.json` in OpenIDEA's plugins directory
  (`~/Library/Application Support/ai.l0ng.openidea/plugins/links.json` on macOS, or
  `$OPENIDEA_PLUGINS_DIR/links.json`), creating `{ "paths": [ "<folder>" ] }` when the file does not exist.

Then *Settings › Plugins › Reload* and grant the capabilities. **A version that asks for a new capability stays off
until you allow it:** the *Hole* tool window disappears, and *Settings › Plugins* shows Hole as *Needs permission*
with a *Review Permissions…* button (a linked folder too). If Hole is not listed there at all, link the folder
again. After a rebuild, *Reload* picks up a changed
manifest; when the version in `plugin.toml` did not change, toggle the plugin off and on to reload its page.
`host::log` lines go to the IDE log (*Help › Show Log*), debug lines with `RUST_LOG=info,ide_plugin=trace`.

### A separate development IDE

To keep the plugin out of the OpenIDEA you work in (the counterpart of the IntelliJ plugin's `gradlew runIde`), run
a debug build of OpenIDEA from source. A debug build takes its identifier from its checkout's path
(`ai.l0ng.openidea.dev.w<hash>`), and its settings, plugins, logs and single-instance lock all follow that
identifier, so it runs next to the installed IDE without sharing anything with it. The installed IDE cannot do this:
the single-instance lock follows the identifier, not the `OPENIDEA_*_DIR` folders, so a second launch only focuses
the running one.

1. On the host, check out `v0.1.58` (`OPENIDEA_TAG`) in the `$OSS_PROJECT_PATH/openidea` sibling (it is read-only only
   inside the sandbox). Install the Xcode Command Line Tools on macOS (`xcode-select --install`) and
   [mise](https://mise.jdx.dev), then run `mise trust && mise install && mise run setup` in that checkout: its
   `mise.toml` pins Rust, Node.js and pnpm (details in `docs/en/contribute/setup.mdx` there).
2. `mise run ide` in this repository (or `scripts/dev-ide.sh`). It adds this folder to the `links.json` of the debug
   IDE's plugins directory when it is not there yet, then runs `mise run dev` in the OpenIDEA checkout. The first
   run is a full debug build (several minutes, about 9 GB in `target/`); later runs are incremental and reopen the
   IDE's previous state. It warns when the checkout is not at `OPENIDEA_TAG`.
3. Allow the plugin in the development IDE's *Settings › Plugins*, as above. Unlink it from the installed IDE with
   `openidea-plugin unlink "$OSS_PROJECT_PATH/openidea-hole-plugin"` or by removing it from that IDE's `links.json`.

The script only links and starts the IDE; build the plugin as usual (`scripts/build.sh`, in the sandbox or on the
host) and use *Reload* in the development IDE.

Things worth checking by hand after UI changes: light and dark theme; a sandbox start (*New Sandbox…*, `+`,
Shift+click for a debug shell) — the tab title follows the agent's terminal title, the dot turns from amber to
green; typing, Ctrl+C, Ctrl+R and Escape reach the agent; a large paste; resizing the tool window; closing a tab
(the instance leaves `hole list` within a few seconds); `/exit` in the agent (the tab closes); a start that Hole
refuses (e.g. an unknown profile in the settings: a notification, no tab) and a failing start (the tab stays with
*Exited with code N*); Restart of a running tab (a question first) and of an exited one; nine starts (the ninth is
refused); revoking the optional `process:git` in *Settings › Plugins* while a sandbox runs (the IDE ends the terminal without
telling the page; the tab ends as *Exited* within about 15 s); the header: the project label (`main`, `… (worktree)`, `… (external)`; the folder name without `process:git`), the
Network and Docker pills staging a change with Apply restarting with it (the question names the changes), the
information dialog's Copy (with and without `clipboard`), the Settings Files gear opening the global and the project
file (inside the project in an editor, outside in the system editor or as a copied path) and creating a missing one;
the New Sandbox dialog (suggestions, *Browse…*, the settings links with Open and Create, the preview, the
Docker-in-Docker hint *enabled by the settings* with Hole 2.8.0, validation, Start and Start in Debug Shell, Save as
Favourite… with its three answers); Edit Favourites (add, copy, remove, *Stored in*, an empty project path); `+`
(the popup under it, filtering, the arrow keys, Escape, a click outside, `+` again, the focus back in the terminal,
a short tool window scrolling the list) and the commands *Hole: New Sandbox…* / *Hole: Start Favourite…* (also with
the tool window never shown since the IDE started, and with two IDE windows); the look in Islands Light, Islands Dark
and a colour theme (tabs of a focused and an unfocused pane, hover on the header icons and the clickable pills, the
dialogs with the IDE's one title and Close); a favourite with a stored path, a missing stored
path (warning, then the location popup), the location popup (worktrees, *Open External Folder…*, a recent folder and
its ×, filtering, Shift for Debug Shell); the empty state's favourites (five at most, *More…*) and their update after
saving in another IDE window; two IDE windows with the Hole tool window open (a start from one window's dialog opens only there); the Network dialog
(Allowed, Host gateway, Blocked; Add with the three choices and Escape, a refused value under the input, Allow /
Allow on Ports… / Allow `*.parent`, Remove of a runtime entry and of a saved one with the restart offered after
closing, *Saved in* and the profile source with Hole 2.8.0); the Libraries dialog (Add to either file, Edit, Remove,
⚠ duplicates, *restart to apply* after reopening, the restart offered after closing); image paste with a screenshot on the clipboard (Cmd+V on macOS; the path appears as a bracketed paste; with *Image
paste* off a warning once), the paste folder gone after the sandbox ends, a path link (relative, absolute,
`path:12:5`, a path Claude Code wrapped at the right edge or in a table cell); the terminal's keys (⌘F in a focused
terminal opens the find bar and the IDE does nothing else; ⌘← / ⌘→ / ⌘⌫ and ⌥← / ⌥→ / ⌥⌫ in Claude Code's prompt
and in a debug shell's bash; ⇧⌘← sends nothing odd; Shift+Enter a new line in Claude Code and Codex, Enter submits,
⌥↵ still a new line, in a debug shell Shift+Enter does not run the line); the find bar (highlights in the scrollback,
the counter, Enter / Shift+Enter, ⌥C / ⌥W / ⌥X toggle and type nothing, Escape closes and the next key goes to the
agent, the current match visible over the selection, *Find in Terminal* from the tab menu, two panes, a tab switch
closes it, the terminal keeping its full height with the bar open, Islands Light and Dark), OSC 52 copy
(`printf '\e]52;c;%s\a' "$(printf 'žluťoučký' | base64)"` in a debug shell), a path link after emoji or CJK text; split panes (*Split Right* / *Split Down* / *Unsplit* from a tab's context menu,
dragging a tab between panes and to each edge, dragging a divider, a new sandbox from each pane's `+` and from a
dialog opened by it, closing the last tab of a pane, the sandbox keeping its session through every move);
session tracking with
Hole 2.8.0 and `"~/.claude": "~/.claude"` in `files.include` (the consent question at the first Claude Code start,
*Track Sessions* / *Not Now* / Escape; the session popup with *Loading sessions…* at the next start, the filter, a
resumed session, *New Session*, Escape starting nothing; Restart continuing the session after `/clear`; the settings
page's *Track* / *Don't track*; Codex's one-time *Hooks need review*; `--continue` in the agent arguments and a
missing `fs.read:~/.claude` naming the reason in the tab), and the older-Hole bar with Hole 2.7 (*Don't show again*,
*I have updated*).
