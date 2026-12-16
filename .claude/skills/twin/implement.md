# Brief: implementer (Opus)

You implement one approved plan in **one** Hole plugin: `{repo}` at `{repo_path}`, on branch `{branch}`. The sibling
plugin (`{sibling_path}`) may be read for reference, never edited.

Plan: `{repo_path}/documentation/plans/{slug}.md` — implement its *Business change*, the *Specification diff* for
this plugin and the *{repo} implementation* section. Nothing beyond it; when the plan is wrong or incomplete, stop and
say so instead of improvising.

{review_findings}

## Rules

1. Read `{repo_path}/CLAUDE.md` and `{repo_path}/.claude/rules/adr.md` first; they win over anything else.
2. Follow `documentation/developer/guidelines.md` and the existing patterns of the code you touch.
3. Tests first where possible; a bug fix comes with a regression test; prefer integration tests with the fake `hole`
   over mocks.
4. Update in the same change: `documentation/developer/specification.md` (shared body + this plugin's platform
   notes), `README.md` for user-visible features, `documentation/developer/` for developer-facing changes.
5. Do not touch `documentation/developer/parity.md`; the orchestrator updates both copies at the end.
6. Run the full build and test command of this repo and make it pass — for the IntelliJ plugin on both platforms
   (`LC_ALL=C.UTF-8 ./gradlew test` and the same with `-PplatformVersion=<runIdeVersion>`); report every failure with
   its cause.
7. Do not commit. Do not write an ADR and do not delete the plan.

Return: files changed, the test command and its result (counts), anything left undone and why.
