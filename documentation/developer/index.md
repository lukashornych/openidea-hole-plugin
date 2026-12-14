# Hole plugin for OpenIDEA — Developer Documentation

The Hole plugin is an [OpenIDEA](https://github.com/l0ng-ai/openidea) plugin that starts, manages and switches
between [Hole](https://github.com/lukashornych/hole) sandboxes from a bottom tool window. Each sandbox runs
`hole start` in a pseudo terminal owned by the tool window's web page; the plugin talks to Hole only through its CLI.
It is a rewrite of the [IntelliJ plugin](https://github.com/lukashornych/jetbrains-ide-hole-plugin)
(`$OSS_PROJECT_PATH/jetbrains-ide-hole-plugin`), whose behaviour it follows.

This documentation is aimed at developers working on the plugin itself. For user-facing documentation
(installation, requirements, limitations), see the [README](../../README.md). Hole's own behaviour is documented in
the [Hole README](https://github.com/lukashornych/hole#readme).

## Recommended reading order

0. [Development environment](development.md) — prerequisites, build and test commands, the fake `hole` script,
   trying the plugin in OpenIDEA, developing inside a Hole sandbox
1. [Specification](specification.md) — the behaviour of the plugin: every window, dialog, action and lifecycle
   rule. It is the source of truth for *what* the plugin does; paragraphs that differ from the IntelliJ plugin are
   marked, and [Parity](parity.md) lists what differs and why
2. [Platform](platform.md) — the OpenIDEA facts the design depends on: web view, PTY bridge, limits, capabilities,
   what is not available, and the spike that measured them
3. [Architecture](architecture.md) — who owns what (page, code, `hole-core`), the crates and their modules, the
   call budget and the host runner, the page ↔ code messages
4. [Guidelines](guidelines.md) — toolchain, Rust and TypeScript conventions, non-negotiable rules, testing, git
   workflow
5. [Recipes](recipes.md) — add a sandbox option, call a new Hole command, extend the fake `hole`, add a page
   message, pre-PR checklist
6. [Build & release](build-and-release.md) — build, packaging, versioning, CI workflows
7. [Decision records](../adr/README.md) — why things are the way they are; search before touching an area, write
   one when a change clears the bar in `.claude/rules/adr.md`

## Repository layout

```
plugin.toml                    manifest: views, dialogs, commands, settings, capabilities with reasons
Cargo.toml, rust-toolchain.toml, mise.toml
crates/hole-core/              pure Rust, no SDK, native tests: model, Hole CLI clients and parsers, command
                               builder, version gate, Hole path rules, settings JSON edits, worktree parsing,
                               agent session readers
crates/hole-plugin/            cdylib for wasm32-wasip2: SDK glue only — page message router, host adapters
web-src/                       Vite + Preact + TypeScript: the tool window page and the dialog pages
web/                           built page (git-ignored)
dist/plugin.wasm               built component (git-ignored)
tests/fake-hole/hole           fake Hole CLI (POSIX sh, see development.md)
tests/samples/                 JSON / JSONL samples: hole-list/, hole-modify/, agent-sessions/
tests/protocol/                page ↔ code message fixtures, parsed by the Rust and the TypeScript tests
scripts/                       bootstrap, build, package, version check, ADR index, dev IDE; versions.env
documentation/developer/       this documentation
documentation/adr/             architectural decision records (see .claude/rules/adr.md)
documentation/analysis/        analyses — git-ignored working notes, never committed
documentation/plans/           implementation plans — git-ignored working notes, never committed
.github/                       dev.yml (verify dev and its PRs), release.yml (release from main), setup action
.hole/                         Hole sandbox settings and setup hooks for developing this repository
```

## Documentation rules

- **User-facing** changes (new features, changed behaviour, requirements, capabilities) must be reflected in the
  [README](../../README.md) and in the [specification](specification.md).
- **Developer-facing** changes (architecture, internals, conventions) must be reflected in these files, in the
  same change as the code.
- Keep the source code free of plan-level commentary; see [guidelines](guidelines.md#comments).
