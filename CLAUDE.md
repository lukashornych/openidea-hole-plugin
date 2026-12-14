# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

[OpenIDEA](https://github.com/l0ng-ai/openidea) plugin for managing [Hole](https://github.com/lukashornych/hole)
sandboxes: a bottom tool window in which each tab runs `hole start` in a terminal, with dialogs for starting
sandboxes, favourites, settings file links and a runtime network editor. The plugin talks to Hole only through its
CLI. It is a rewrite of the IntelliJ plugin (`$OSS_PROJECT_PATH/jetbrains-ide-hole-plugin`), not a port: OpenIDEA
plugins are WebAssembly components with a Rust SDK and HTML pages.

Technology stack: Rust (edition 2024) compiled to `wasm32-wasip2` with the OpenIDEA plugin SDK (`openidea-plugin`,
git tag `v0.1.58`, plugin API `^1.21`); the tool window and dialogs are a Vite + Preact + TypeScript page
(`web-src/`) with xterm.js as the terminal.

### Sibling checkouts

`$OSS_PROJECT_PATH` holds this repository and three siblings, mounted in the Hole sandbox (`.hole/settings.json`):

- `$OSS_PROJECT_PATH/jetbrains-ide-hole-plugin` — the IntelliJ plugin, the **sibling** of this one: the same
  behaviour on another platform, developed together with it (see *Developing both plugins* below). Edit it only
  through the `twin` skill.
- `$OSS_PROJECT_PATH/openidea` — OpenIDEA sources: plugin reference (`plugins/README.md`), WIT, the Rust SDK. It
  follows `main`, which is ahead of the API this plugin targets: read them **at the tag**,
  `git -C "$OSS_PROJECT_PATH/openidea" show v0.1.58:<path>`. Function names differ between the WIT/README and the
  Rust SDK; the SDK source is what the code calls. Never modify it.
- `$OSS_PROJECT_PATH/hole` — Hole sources; its README documents the CLI contract. Never modify it.

### Developing both plugins

Features and fixes are developed for both plugins with the `twin` skill (`.claude/skills/twin/`, identical in both
repositories): it mirrors an analysis, a plan or a finished change into the sibling as business behaviour, plans both
plugins at once, implements and reviews per plugin, and reports what is not in parity. What differs between the
plugins, and why, is in [parity](documentation/developer/parity.md) (identical in both). Building the sibling needs the
sandbox's `twin` Hole profile (`hole start claude:twin .`). Details:
[guidelines — sibling plugin](documentation/developer/guidelines.md#sibling-plugin).

## Documentation

Developer documentation lives in `documentation/developer/` — **read it before analyzing source code**:

- [index](documentation/developer/index.md) — TOC with recommended reading order and repository layout
- [development](documentation/developer/development.md) — prerequisites, build and test commands, the fake `hole`
  script, manual testing in OpenIDEA, developing inside Hole
- [specification](documentation/developer/specification.md) — the behaviour of every window, dialog, action and
  lifecycle rule; the source of truth for *what* the plugin does
- [platform](documentation/developer/platform.md) — the OpenIDEA facts the design depends on, measured in the
  spike: web view and PTY bridge, limits, capabilities, what is not available
- [architecture](documentation/developer/architecture.md) — who owns what, the crates and their modules, the call
  budget and the host runner, the page ↔ code messages
- [guidelines](documentation/developer/guidelines.md) — toolchain, Rust and TypeScript conventions, non-negotiable
  rules, testing, git workflow
- [recipes](documentation/developer/recipes.md) — add a sandbox option, call a new Hole command, extend the fake
  `hole`, add a page message, pre-PR checklist
- [build & release](documentation/developer/build-and-release.md) — build, packaging, versioning, CI workflows

When implementing or changing any functionality, it HAS TO BE REFLECTED in the documentation files: behaviour in
the specification (and user-visible features in `README.md`), developer-facing changes in `documentation/developer/`.

### Source code pollution

Don't overcomment the source code itself; focus documentation into `documentation/developer/`. Doc comments and
comments keep only what the code cannot express (a Hole contract, a platform quirk, a non-obvious reason) — never
implementation-plan content like phases, task lists or references to plans and analyses.

## Building

```bash
cargo test                      # Rust tests (native; the fake `hole` script, no Docker needed)
pnpm -C web-src test            # page tests (vitest + jsdom)
pnpm -C web-src lint            # TypeScript type check
scripts/build.sh                # page -> web/, component -> dist/plugin.wasm, then `openidea-plugin check .`
scripts/package.sh 1.2.3        # build/lukashornych.hole-1.2.3.oiplugin
scripts/generate-adr-index.sh   # ADR index (--check only verifies)
scripts/check-versions.sh       # pinned versions in .hole/setup.d, mise.toml and rust-toolchain.toml = scripts/versions.env
scripts/dev-ide.sh              # host only: a separate debug OpenIDEA with this plugin linked (mise run ide)
```

Run the Rust tests with a UTF-8 locale (`LC_ALL=C.UTF-8`). The plugin is tried out in OpenIDEA on the host, which the
sandbox cannot reach: the developer links the folder (see [development](documentation/developer/development.md)).

## Constraints

- Rust (edition 2024) for the plugin code, TypeScript (strict) for the page; no Java.
- OpenIDEA plugin API `^1.21` and the SDK at tag `v0.1.58`; only released API; no `ide.commands` capability.
- Supported Hole: 2.6.0 or newer; `hole settings resolve` only behind a version gate for 2.8.0 or newer — everything
  behaves as before with an older Hole.
- Hole is the source of truth: use its machine-readable CLI only; never read its internal files or parse its
  human-readable output.
- Never log the environment, settings file contents or full `hole start` command lines (agent arguments may hold
  API keys).
- Commands are argument lists, never shell strings; `hole start` runs directly as the PTY program.
- The page owns the sandboxes; the plugin code is a stateless worker (it may be reclaimed after 5 idle minutes).
  While any PTY lives the page calls the code regularly, and it never relies on `pty-exit` alone — see
  [platform](documentation/developer/platform.md).
- Minimal dependencies: each new crate or npm package needs a reason in the PR; everything in the page is built from
  source (no vendored minified files).
- Test data must be anonymised (no real user paths or customer project names).

## Layout

- `crates/hole-core/` — pure Rust, no SDK, native tests: model, Hole CLI clients and parsers, command builder,
  version gate, Hole path rules, settings JSON edits, worktree parsing, agent session readers.
- `crates/hole-plugin/` — the `cdylib` component: SDK glue only (page message router, host adapters).
- `web-src/` — the tool window and dialog pages (Vite + Preact + TS); built into `web/`.
- `tests/fake-hole/hole` — POSIX `sh` script that mimics Hole 2.6.0 (and 2.8.0's `settings resolve`); switches
  documented in its header. `tests/samples/` — JSON / JSONL samples. `tests/protocol/` — page ↔ code message
  fixtures shared by the Rust and TypeScript tests.

Prefer integration tests against the fake `hole` over mocks. Every bug fix comes with a regression test.

## Mandatory advisor calls (cost discipline)

ALWAYS call advisor() BEFORE:

- Invoking /batch or any skill that spawns multiple parallel Agent calls
- Spawning 3+ Agent tool calls in a single turn
- Committing to a multi-hour delegation plan (10+ work units)
- Any action that crosses multiple repositories

Non-negotiable. A 30-second advisor call is cheaper than a failed 90M-token orchestration. Advisor sees the full
transcript and will flag memory-rule violations, cost concerns, and fan-out mistakes before they happen.

## Analyzing, planning and ADR

When an analysis of a problem is requested, do not write an implementation plan, just state the facts the developer
and their team need to know to make a decision. These documents are stored inside this project at
`documentation/analysis/`.

If an implementation plan of a specific request is requested, write a detailed implementation plan and store it
inside this project at `documentation/plans/`, and delete it after an ADR record is written (see below).

`documentation/adr/` holds one dated record per line of work — what was done, when, why, which alternatives were
declined **and why they lost**, and what it relates to. It is the project's memory of reasoning; the code only
remembers outcomes.

- Before starting work, search it for the area you are touching and read the "Consequences & open follow-ups" of
  every hit — known traps and deliberately-deferred work live there.
- After finishing work that clears the bar, write the record and delete the `documentation/plans/` it replaces. Not
  optional, and not a follow-up task.
- Never attribute anything to a customer — see "No customer attribution" in `.claude/rules/adr.md`.
- In-flight plans `documentation/plans/` and analyses `documentation/analysis/` are never committed to git. They are
  working notes, not a deliverable. They are git-ignored, and no tracked file may link into them.
- A plan must leave the disk when the work finalizes — merged, abandoned, or decided against. Two exits, no third:
  write the ADR and delete the plan, or delete the plan outright.
- The bar defaults to no. All three must hold: a genuine fork (a reasonable alternative was rejected for a reason the
  code doesn't show), reasoning that outlives the change (it constrains work beyond the files you touched), and
  nothing cheaper that carries it (a commit message or a code comment is the first choice). Never for renames,
  dependency or toolchain version bumps, fixture or fake `hole` tweaks, or anything the diff plus its commit message
  already explains.

Template: `documentation/adr/TEMPLATE.md`. Index: `documentation/adr/README.md`, generated by
`scripts/generate-adr-index.sh`. Full rules: `.claude/rules/adr.md`.

## Git Workflow

- `main`: released versions only — every push to `main` triggers the release workflow
- `dev`: current development (target for PRs and feature branches)
- Feature branches: created from `dev`
- Use [conventional commits](https://www.conventionalcommits.org/) — release versioning depends on this (`feat:`
  bumps minor, `!`/`BREAKING CHANGE` major, everything else patch); keep the description coarse and do not mention
  any author
- Details: [guidelines — git workflow](documentation/developer/guidelines.md#git-workflow)
- Do NOT commit any changes unless explicitly asked.
