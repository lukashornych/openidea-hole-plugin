---
title: Both Hole plugins are developed together through a per-repository twin skill that ports business behaviour, not code
date: 2026-12-16
updated: 2026-12-16 14:00
status: accepted
kind: process
issues: []
prs: []
areas: [.claude/skills/twin, .hole/settings.json, documentation/developer/parity.md, documentation/developer/guidelines.md]
supersedes: []
superseded-by: []
relates: [2026-12-10-selection-goes-to-the-agent-through-an-intention-and-the-pty]
---

# Both Hole plugins are developed together through a per-repository `twin` skill that ports business behaviour, not code

The IntelliJ plugin (`jetbrains-ide-hole-plugin`, Java on the IntelliJ Platform) and the OpenIDEA plugin
(`openidea-hole-plugin`, Rust → WebAssembly with a Preact page) implement the same behaviour and share no code. Every
feature or fix is developed for both with the `twin` skill (`.claude/skills/twin/`, byte-identical in both
repositories): it mirrors an analysis, a plan or a finished change into the other plugin as business behaviour, plans
both at once, and runs implementation and review per plugin with a fixed agent pipeline. A parity ledger
(`documentation/developer/parity.md`, identical in both) lists every feature-level difference and why; a `twin` Hole
profile lets one sandbox build both plugins.

## Why

The OpenIDEA plugin started as a rewrite of the IntelliJ one, with the IntelliJ plugin as a read-only reference.
Once both were developed, every feature had to be analysed, planned and implemented twice, by hand, with separate
plans in two repositories, and nothing recorded which differences were deliberate (platform) and which were simply not
done yet. The constraints that made this non-obvious: the two codebases cannot share code, a feature may start in
either plugin (a platform may make something possible first, a bug may surface in one), and each repository keeps its
own rules, ADRs, CI and releases.

### Previous state

The OpenIDEA `CLAUDE.md` named the IntelliJ plugin "the reference implementation, read-only"; its specification was a
copy of the IntelliJ one with `> **OpenIDEA:**` notes. Differences between the plugins lived only in those notes.

## Options considered

### Option A — a skill in each repository (chosen)

The same skill in both repositories; whichever plugin the work starts in, the skill mirrors it into the other.

- **Pros:** each repository stays self-contained (rules, ADRs, CI, releases, conventional commits); symmetric; the IDE
  opens a real repository; Hole's git features work.
- **Cons:** the skill, its briefs and the ledger exist twice and can drift — `/twin status` diffs them.

### Option B — a parent monorepo holding both checkouts (declined)

A plain (non-git) directory, or a local git repository linking both, used only for Hole settings and the skill.

- **Pros:** one place for the skill; one sandbox sees both.
- **Cons:** a third place to keep in line with two sets of repository rules; a feature still needs a branch in each
  repository.
- **Rejected because:** Hole derives its git features from the project it starts in. For a project that is not a
  working tree root it skips worktree links and the worktree pool (`internal/worktree/worktree.go`: "not a git
  repository, skipping worktree links"; a git repository linking the plugins as submodules derives them for the
  parent, not the plugins), and the plugin's own `git worktree list` sees the parent too. Both repositories mounting
  each other read-write gives the one thing the monorepo would add. Revisit if Hole learns to derive worktrees for
  nested repositories.

### Ported unit — business behaviour (chosen) vs. a code diff (declined)

- **Rejected because:** a diff cannot be translated between Java on the IntelliJ Platform and Rust/TypeScript on
  OpenIDEA; translating it loses the reasons the code is as it is. The skill carries the specification change, the
  ADR reasoning and the commit intent; code is an illustration only. This works only while both specifications keep
  the same chapters and the same shared text.

### Sandbox — a `twin` Hole profile (chosen) vs. implementing the sibling only in its own sandbox, or both toolchains in the base sandbox (declined)

- **Only in its own sandbox — rejected because** the developer wants to develop both at once from one session.
- **Both toolchains in the base sandbox — rejected because** everyday work would pay for a larger image, a slower
  setup and a wider network allow-list.
- The profile adds the sibling's dependencies and network hosts (copied — Hole cannot reference another repository's
  settings) and references the sibling's setup hooks by absolute path (Hole expands `$VAR` in hook paths), so the hooks
  cannot drift. A setup hook is part of the image identity, so `twin` gets its own image.

### Ledger — a separate `parity.md` (chosen) vs. only platform notes and commit trailers (declined)

- **Rejected because:** notes and trailers cannot say "missing, to port" for a feature older than the convention. The
  ledger lists only differences: a feature both plugins have has no row, so porting removes its row.

## Decision

**Chosen: Option A**, business-level porting, the `twin` profile and the ledger. Mirror depth equals source depth (an
analysis yields only an analysis on the other side; nothing passes a plan without the developer's approval). The agent
pipeline is fixed: Opus analyses, Fable reviews analyses and writes the plan, Opus implements, Fable reviews, one agent
at a time, at most two fix rounds.

## Key technical details

- `.claude/skills/twin/SKILL.md` and the briefs `analyse.md`, `plan.md`, `implement.md`, `review.md` — identical in both
  repositories; whoever edits one copies it.
- Specification convention: shared body identical in both; `> **IntelliJ:**` / `> **OpenIDEA:**` notes for a paragraph
  of one plugin; a platform-only section opens with a note naming its reason. `guidelines.md` → *Sibling plugin*.
- Commit trailers `Parity: <slug>` (both repositories) and `Ported-From: <repository>@<sha>`.
- `.hole/settings.json` of each repository: both mount each other read-write; the `twin` profile carries the
  sibling's toolchain. The IntelliJ base settings declare the JDKs (`openjdk-21-jdk-headless`,
  `openjdk-25-jdk-headless`) so other developers see what the build needs.
- IntelliJ Platform facts are checked in bytecode against both the compile baseline and the IDE the plugin is developed
  against; sources are not available in the sandbox.

## Verification

- The `twin` profile was started in both repositories (debug shells) and each built and tested the sibling.
- First run: the IntelliJ port of *Send a selection / Send files* (see the related record) went through analysis,
  three plan revisions, three implementation stages with reviews and the final checks; its gaps were folded into the
  skill (scope of dependent rows, source-side specification edits, platform binaries for verification, staged
  implementation, final checks, crash recovery, pre-existing analyses).

## Consequences & open follow-ups

- The Gradle cache lives in the sandbox and is lost on every sandbox restart; downloading both platforms again takes
  tens of minutes. Mounting `~/.gradle` from the host is the developer's global choice.
- `/twin status` has not been run yet.
- The copied `dependencies` / `network.allow` of the `twin` profiles drift silently unless `/twin status` is run.

## Related work

- [2026-12-10-selection-goes-to-the-agent-through-an-intention-and-the-pty](2026-12-10-selection-goes-to-the-agent-through-an-intention-and-the-pty.md) — the feature of the skill's first run, ported to the IntelliJ plugin. The same record exists in `jetbrains-ide-hole-plugin`.

## Timeline

- **2026-12-14** — options weighed; skill, ledger, `twin` profiles and the specification convention committed
- **2026-12-15** — merged into `dev`; first run (port of send-to-agent) started
- **2026-12-16** — gaps from the first run folded into the skill
