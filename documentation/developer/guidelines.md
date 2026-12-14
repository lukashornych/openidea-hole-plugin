# Guidelines

## Toolchain

- **Rust** (edition 2024), version pinned in `rust-toolchain.toml` and `scripts/versions.env`; the component is
  built for `wasm32-wasip2` (no `cargo-component`, no `wasm-tools`).
- **OpenIDEA plugin API `^1.21`** (`engines.openidea` in `plugin.toml`) and the Rust SDK from the git tag
  `v0.1.58`. Only released API: read the plugin reference, WIT and SDK at that tag
  (`git -C "$OSS_PROJECT_PATH/openidea" show v0.1.58:<path>`), never at `main`. Moving to a newer API raises
  `engines.openidea`, the tag in `Cargo.toml`, `OPENIDEA_TAG` and the setup hooks together.
- **No `ide.commands` capability** (it runs any IDE action and is a hard sell in review).
- **Node.js and pnpm** at the pinned versions; the page is TypeScript (strict) with Preact, built by Vite.
- **Supported Hole:** 2.6.0 or newer. A feature that needs a newer Hole raises the minimum version, the README and
  the specification in the same change — unless the feature can be off with an older Hole: then it gets its own
  version gate (like `hole settings resolve`, 2.8.0) and every path behaves as before below it.

### Dependencies

Minimal: every new crate or npm package needs a reason in the PR. Today the Rust code depends on the SDK and on
`serde` / `serde_json`, which the SDK pulls in anyway; `serde_json` has `preserve_order`, so a settings file the
plugin edits keeps its key order. Version, path and date matching is hand-written (no `regex`, `chrono`), and so are
the test temporary directories (no `tempfile`). The page depends on Preact and xterm.js (`@xterm/xterm` with the
`fit` and `unicode11` addons): OpenIDEA gives plugin pages no terminal, and its own terminal is built on xterm.js
too. The page is built from source in this repository
(marketplace rule: no bundled minified code); third-party code bundled into the page is listed in `NOTICE` together with
the full text of its licence (copyright and permission notice) — a link or licence name is not enough, and
`openidea-plugin pack` ships only `LICENSE`, `NOTICE`, `README.md` and similar fixed names, so the texts live in
`NOTICE` itself. `scripts/build.sh` fails when a runtime dependency of `web-src/package.json` has no section there.
Markup or CSS copied from OpenIDEA's own components keeps its licence and goes into `NOTICE` too.

## Design rules

- **The page owns the sandboxes.** PTY sessions belong to the frame that spawned them, so the tab list, each tab's
  state machine, the terminals and the poll timer live in the tool window page. The plugin code is a **stateless
  worker** answering the page's requests; the host may reclaim it after 5 idle minutes.
- **Keep the code alive and never trust `pty-exit` alone.** While any PTY lives, the page calls the code at least
  every few minutes (the `hole list` poll does) and calls it before its first `pty-spawn`; a status change of the
  plugin (reclaim, crash, activation, reload) resets every PTY without telling the page — so the code never panics
  and keeps within its call budget. A session ended by `pty-kill` or by
  the host sends nothing: the page learns the end from its own kill or from `hole list`. See
  [platform](platform.md#pty-bridge).
- **Calls are serialised.** One plugin instance runs one call at a time; CLI calls get explicit timeouts, anything
  that may exceed 5 s runs inside `host::begin_task`, and the page never sends a new poll while the previous one is
  unanswered.
- **Blocking host prompts** (`pick`, `confirm`, `pick_directory`) hold the plugin's only thread: use them only from a
  call the user started and that does nothing else; prefer in-page UI for anything shown while sandboxes run.
- **Plugin messages never use `op`** — the page channel also carries the host's own protocols keyed by `op`. Every
  plugin message is `{ "hole": 1, "kind": "request" | "reply" | "event", "id"?, "type", … }`; the types are defined
  once in Rust (`serde`) and mirrored in TypeScript, and both test the same fixture files.

## Rust conventions

- Pure logic goes into `hole-core` (no SDK, native tests); `hole-plugin` only adapts it to the host.
- Value types are plain structs with `serde`, parsed leniently (unknown fields ignored, missing ones defaulted).
- Errors are typed (`thiserror`-style enums are fine once the dependency has a reason); never `unwrap` on input from
  Hole, the page or the file system.
- `cargo fmt` and `cargo clippy -- -D warnings` are clean.

## TypeScript conventions

- Strict mode; no `any` in new code except at the JSON boundary, where it is narrowed at once.
- Decisions (what is shown, enabled, which text) live in DOM-free models tested with vitest; components render the
  model and forward events.
- The page uses only the `--openidea-*` CSS variables for colours and fonts, so it follows the IDE theme.

### Page styles

The pages look like OpenIDEA's own UI, which is IntelliJ's new UI ("Islands"): `web-src/src/ui/kit.css` carries
OpenIDEA's metrics (`src/ui/*.module.css`, `DESIGN.md` at the SDK's tag) onto the variables a plugin frame gets.

- Use the kit, not new one-off styles: `k-btn` (and `.buttons` / `.form` / `.toolbar > button`, which get it),
  `button.primary` for the one default action, `k-ib` for an icon button, `k-chip`, `k-popup` with `k-list` /
  `k-row` / `k-sect` / `k-sep` (through `ListPopup`), plain `input` / `select` (styled globally), `.table` inside a
  `.table-panel` with its `.toolbar`.
- Metrics follow OpenIDEA: 24 px rows, 28 px buttons and fields, 24 px icon buttons, 28 px tabs in a 34 px bar
  (the height of the corner the IDE leaves, so its buttons line up); radius 4 (controls, rows), 6 (tabs, icon
  buttons, chips), 10 (popups); text 12 or 13 px.
- Colours: only `--openidea-*`, or a `--k-*` token of the kit. OpenIDEA keeps the hover wash, the control edge, the
  tab colours and the popup surface internal; the kit derives them with `color-mix` (values for Islands Dark / Light
  in its comments). When OpenIDEA exposes one of them, use it instead.
- Icons: `Icon` from `ui/icons.tsx` — expui SVGs copied unmodified from OpenIDEA (`ui/expui/`, see `NOTICE`), or
  one drawn there in their style when OpenIDEA has no monochrome one. Never a Unicode glyph or emoji as an icon. An
  icon-only button has `aria-label` and `title`.
- A dialog page draws no title and no Close or Cancel button: the IDE draws its title bar and its Close (a button on
  macOS, × elsewhere). Its context goes into a `.context` line; its own buttons are only the actions (Start, OK).
- Popups are the page's own (`ListPopup`): IDE popup dialogs open centred in the IDE window at a fixed size.

### Comments

Doc comments and comments explain constraints and non-obvious reasons — a Hole contract, a platform quirk, why the
obvious alternative does not work — not what the next line plainly does. Business logic gets a doc comment.

Keep the source free of plan-level commentary: no phases, task numbers or references to implementation plans,
analyses or other working notes that are not committed. Extended documentation belongs in
`documentation/developer/`; reasoning behind decisions in [ADRs](../adr/README.md).

## Non-negotiable rules

- **Never log** the process environment, settings file contents or full `hole start` command lines — agent arguments
  may hold API keys. Error messages name the command and exit code, never the environment. Error logs include
  actionable context (instance ID, project path, exit code).
- **Hole is the source of truth.** Ask Hole through its machine-readable CLI; never read Hole's internal files,
  compute its settings paths or parse its human-readable output.
- **Commands are argument lists**, never shell strings; `hole start` runs directly as the PTY program.
- **Stop a sandbox with `pty-kill`** (the host sends a hangup to the process group, then a kill); Hole's watchdog
  finishes the teardown.
- **Files the plugin creates for itself** (paste and session folders) live under `fs::plugin_dir()`; it creates and
  deletes them only at paths it computed there.
- **No generic GUI for Hole's settings content; day-to-day settings may get a narrow editor** (today the Network
  entries and the Libraries). Such an editor changes only its key, keeps the rest of the document (two-space indent,
  key order, untouched entries in their form) and never touches `profiles`.
- **Behaviour changes update the [specification](specification.md)** in the same change; user-visible ones and every
  new capability (with its reason) the README too.

## Testing

- **TDD where possible.** Every bug fix comes with a regression test.
- **Prefer integration tests against the fake `hole` script over mocks.** Extend the script when a test needs new
  Hole behaviour, and run the opt-in real-Hole test when the plugin starts using a new command or option. See
  [development](development.md#tests).
- Test data must be anonymised: no real user paths, user names or customer project names.

## Sibling plugin

The IntelliJ plugin (`jetbrains-ide-hole-plugin`) and the OpenIDEA plugin (`openidea-hole-plugin`) implement the same
behaviour and share no code. Every feature or fix is considered for both:

- **Specification.** Both `specification.md` keep the same chapters and the same shared text. A paragraph that holds
  for one plugin only is followed by a platform note (`> **IntelliJ:** …` / `> **OpenIDEA:** …`). A section that only
  compensates for something the other IDE does natively (a *platform-only* section) names that reason in its first
  note and has no counterpart in the other specification.
- **Parity ledger.** [parity](parity.md), identical in both repositories, lists every difference: business behaviour
  still `missing` on one side (to port), behaviour the other IDE provides `native`ly, and what a platform makes
  `impossible`. A change that adds or removes such a difference updates both copies in the same change.
- **The `twin` skill** (`.claude/skills/twin/`, identical in both repositories) carries the business change — the
  specification, the reasoning, the intent; never a code diff — into the sibling: `/twin analyze`, `/twin plan`,
  `/twin port`, `/twin implement`, `/twin status`. An analysis is mirrored as an analysis, a plan as a plan, a finished
  change as analysis + plan; implementation follows only an approved plan. Whoever edits the skill copies it to the
  sibling.
- **Sandbox.** Both repositories mount each other read-write. Building and testing the sibling needs its toolchain:
  start the sandbox with the `twin` Hole profile of `.hole/settings.json` (`hole start claude:twin .`), which adds the
  sibling's dependencies, setup hooks (referenced from the sibling, not copied) and network hosts. Its copied
  `dependencies` and `network.allow` must follow the sibling's base settings; `/twin status` reports drift.
- **Commits.** A change made for both plugins carries the trailer `Parity: <slug>` in both repositories; a port adds
  `Ported-From: <repository>@<sha>`.

## Git workflow

- `main`: released versions only — every push to `main` triggers the release workflow and publishes a GitHub
  release.
- `dev`: current development, the target of pull requests and feature branches; every push and pull request is
  verified by the `Dev` workflow.
- Feature branches are created from `dev`.
- Use [conventional commits](https://www.conventionalcommits.org/) — release versioning depends on it:
  `feat:` bumps the minor version, a `!` after the type (`feat!:`) or `BREAKING CHANGE` bumps the major version,
  everything else the patch version. See [build & release](build-and-release.md#versioning).
- Pull requests are labelled (`feature`, `enhancement`, `fix`, `bug`, …) so release notes group them.
