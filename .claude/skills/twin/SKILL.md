---
name: twin
description: Develop the IntelliJ Hole plugin (jetbrains-ide-hole-plugin) and the OpenIDEA Hole plugin (openidea-hole-plugin) together — mirror an analysis, a plan or a finished change into the sibling plugin as business behaviour (not a code diff), plan both plugins at once, implement and review per plugin, and report what is not in parity. Use when the user says "twin", asks to port/transfer/mirror a feature or fix to the other plugin, to plan or analyse something for both plugins, or asks what the other plugin is missing.
---

# twin — one feature, both Hole plugins

> **This folder is identical in both repositories** (`.claude/skills/twin/` of `jetbrains-ide-hole-plugin` and
> `openidea-hole-plugin`). Whoever edits a file here copies it to the sibling in the same step.

The two plugins share **no code** (Java 21 on the IntelliJ Platform vs. Rust → `wasm32-wasip2` with a Preact +
TypeScript page). They share **behaviour**: `documentation/developer/specification.md` of both, and the parity ledger
`documentation/developer/parity.md` (identical in both). This skill carries the *business change* — specification,
reasoning, intent — and lets each side implement it with its own means. A code diff is only an illustration.

## Repositories

Resolve them first; stop if either is missing (`$OSS_PROJECT_PATH` is set in both Hole sandboxes):

| Name | Path | Platform note marker | Build & test |
|---|---|---|---|
| IntelliJ | `$OSS_PROJECT_PATH/jetbrains-ide-hole-plugin` | `> **IntelliJ:**` | `./gradlew test` (needs `java`) |
| OpenIDEA | `$OSS_PROJECT_PATH/openidea-hole-plugin` | `> **OpenIDEA:**` | see its `documentation/developer/development.md` (needs `cargo` with `wasm32-wasip2`, `pnpm`) |

*This* repo = `git rev-parse --show-toplevel`; the other one is the *sibling*. Each repo's `CLAUDE.md` and
`.claude/rules/adr.md` govern work **in that repo** — build commands, ADR `areas`, test rules. Subagents load only the
session repo's `CLAUDE.md`, so every brief for the sibling says to read the sibling's rules first.

## Before anything

1. **Advisor call.** Every mode spawns several agents and crosses repositories — both `CLAUDE.md` make that a
   mandatory advisor trigger. Call it once you know the mode and the input, before the first agent: the `advisor`
   tool when the session has it, otherwise an `Agent` with `model: "fable"` asked to review the intended run.
2. **Slug.** Reuse the slug of the input artifact; otherwise derive a short kebab-case one from the request. The same
   slug names the analysis, the plan, the branch suffix and the `Parity:` trailer in both repos.
3. **Read** `documentation/developer/parity.md` and the ADR hits for the touched area in both repos
   (`rg -l "<area>" documentation/adr/`, "Consequences & open follow-ups").

## Modes

| Command | Input | Output |
|---|---|---|
| `/twin analyze <request>` | a problem or idea | `documentation/analysis/<slug>.md` in **both** repos — never a plan |
| `/twin plan <request or slug>` | a request, or analyses that exist | one plan in `documentation/plans/<slug>.md` of **both** repos |
| `/twin port <slug, branch, commits or ledger row>` | an artifact of this repo, or a `missing` ledger row | its mirror in the other plugin, **at the same depth** |
| `/twin implement <slug> [this\|sibling\|both]` | an approved plan | implementation + review, per repo, one after the other (default `this`) |
| `/twin status` | — | what is not in parity, and whether the shared files drifted |

**Mirror depth equals source depth.** An analysis yields only an analysis on the other side; a plan yields a plan; a
finished change (branch, commits) yields analysis + plan in the sibling. Nothing goes past a plan without the
developer's explicit approval, and nothing is committed unless the developer asks.

## Agents

| Role | Agent call | Brief |
|---|---|---|
| Analyst | `Agent`, `model: "opus"` | [analyse.md](analyse.md) |
| Planner / analysis reviewer | `Agent`, `model: "fable"` | [plan.md](plan.md) |
| Implementer | `Agent`, `model: "opus"` | [implement.md](implement.md) |
| Reviewer | `Agent`, `model: "fable"` | [review.md](review.md) |

- Run agents **one at a time** (the developer's rule for Fable; the gain of parallel analyses is small).
- Fill the brief's placeholders (`{repo}`, `{repo_path}`, `{sibling}`, `{sibling_path}`, `{slug}`, `{request}`,
  `{inputs}`, and per brief `{mode}`, `{branch}`, `{review_findings}` — the reviewer's blocking findings in a fix
  round, empty otherwise) and paste the brief as the prompt; the agent has no other context.
- The orchestrating session does not analyse, plan or implement itself: it resolves inputs, runs agents, passes files
  between them, checks their output exists, and gates on the developer.
- An agent works in **one** repo; the planner alone writes the same plan file into both.

## Pipelines

### analyze

1. Analyst in this repo → `documentation/analysis/<slug>.md` (skip when it exists and the developer points to it).
2. Analyst in the sibling, given the request and this repo's analysis as context → the sibling's analysis.
3. Planner in *analysis-review* mode: makes the two analyses consistent (same business facts, platform facts
   separate), edits both files, lists the open questions.
4. Stop. Report both paths and the open questions.

### plan

1. Missing analyses → run **analyze** steps 1–3 first.
2. Planner in *plan* mode → one plan, written byte-identical to `documentation/plans/<slug>.md` in both repos.
3. Stop for approval. When the developer approves, delete the analyses the plan was made from **in both repos**
   (project rule: an analysis is deleted only after a plan from it is approved). Carry nothing out of them first — the
   planner already did.

### port

Find what the input is: `documentation/analysis/<slug>.md`, `documentation/plans/<slug>.md`, a branch / commit
range, or a **ledger row** (a feature of `parity.md`). The target is the sibling — for a ledger row, whichever plugin
is `missing` (it may be this repo).

- **Analysis** → analyst in the sibling with it as context → planner in *analysis-review* mode → stop.
- **Plan** → analyst in the sibling with the plan as context → planner adds the sibling's section to the plan and
  writes it to both repos → stop for approval.
- **Finished change** → extract the business change: `git diff dev...<branch> -- documentation/ README.md` (a commit
  range: `git diff <first>^..<last> -- …`), the ADR(s) it added, the commit messages; the code diff only as an
  illustration. Then analyst in the target → planner in *plan* mode (the source side's section says "done in
  <sha>") → stop for approval.
- **Ledger row** (a feature that shipped long ago in the other plugin) → the business change is the specification
  section the row names, the commits that introduced it (`git log -S '<section heading>' --
  documentation/developer/specification.md`), their ADRs and the README text; then as for a finished change.

### implement

Per target repo, in the order given (`both` = this, then sibling):

1. **Toolchain check.** `java -version` for IntelliJ; `cargo --version` and
   `rustup target list --installed | grep wasm32-wasip2` for OpenIDEA. Missing → stop with *"Start the sandbox with the
   `twin` profile (`hole start claude:twin .`)."*
2. **Branch.** This repo: the current branch (ask when it is `dev` or `main`). Sibling: the same branch name, created
   from `dev` in its main checkout (a sibling worktree cannot go to `HOLE_WORKTREES_DIR`, which belongs to this
   sandbox). Refuse when the sibling's checkout is dirty or on another feature branch — changes to
   `documentation/developer/parity.md` alone do not count as dirty.
3. Implementer → changes + tests + docs, uncommitted.
4. Reviewer → findings. None blocking → done. Otherwise implementer fixes them, reviewer re-reviews; **at most two
   rounds**, then stop and report what is left.
5. Report per repo: files changed, tests run with their result, review verdict.

After the last repo: write the plan's *Parity* rows into `parity.md` and copy it to the other repo (the orchestrator
does this, not an agent).

When the developer later asks to commit: conventional commits per repo rules, trailer `Parity: <slug>` in both repos,
plus `Ported-From: <repo>@<sha>` when the source was a finished change. When the work finalizes, each repo handles its
plan copy under its own ADR rule (record or delete).

### status

1. Rows of `parity.md` with `missing` on either side.
2. Commits on `dev` of either repo since the last parity change that touch `documentation/developer/specification.md`
   and have no `Parity:` trailer — candidates the ledger may not know.
3. Drift of the files that must be identical: `diff -r` of `.claude/skills/twin/` and `diff` of
   `documentation/developer/parity.md` between the repos.
4. Copied sandbox settings: the `twin` profile of each repo's `.hole/settings.json` against the sibling's base
   `dependencies` and `network.allow` (setup hooks are referenced, they cannot drift).

Report; change nothing.

## Parity rules (every agent gets them)

- A change to the **shared body** of the specification is ported. A change inside a platform note (`> **IntelliJ:**`
  / `> **OpenIDEA:**`) or a **platform-only** section is not. When unsure, ask — never assume a feature is a platform
  compensation.
- Ledger statuses: `yes`, `missing` (business, to port), `native` (the IDE does it, nothing to build), `impossible`
  (the platform does not allow it). A ported feature's row is removed (business behaviour both plugins have is
  not listed); a platform-only feature adds a row with `native` / `impossible` on the other side and the reason.
- The ledger is identical in both repos: whoever changes it writes both copies.
