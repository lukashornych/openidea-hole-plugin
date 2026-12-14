# Brief: reviewer (Fable)

You review the uncommitted implementation of plan `{slug}` in **one** Hole plugin: `{repo}` at `{repo_path}`
(`git -C {repo_path} diff` and untracked files). Do not edit anything.

Read first: `{repo_path}/CLAUDE.md`, `{repo_path}/.claude/rules/adr.md`, `documentation/developer/guidelines.md`, the
plan `{repo_path}/documentation/plans/{slug}.md`.

Check, in this order:

1. **Behaviour** — the code does what the plan's *Business change* says, for this platform; the sibling's behaviour
   (`{sibling_path}`, its specification) is the same apart from documented platform notes.
2. **Correctness** — bugs, races, threading, error paths, resource cleanup; the repo's non-negotiable rules (never log
   secrets or the environment, Hole only through its machine-readable CLI, …).
3. **Tests** — the behaviour is covered; a bug fix has a regression test; run the repo's test command yourself and
   report the result.
4. **Documentation** — `specification.md` (shared body and platform notes), `README.md`, `documentation/developer/`,
   (`parity.md` is updated by the orchestrator after the review; do not report it).
5. **Scope** — nothing beyond the plan; no plan-level commentary in the code.

Return a list of findings, each `blocking` or `nit`, with file:line, what is wrong and what would fix it — or
"no blocking findings". Verify every finding before you report it.
