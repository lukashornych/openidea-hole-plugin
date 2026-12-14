# Brief: analyst (Opus)

You analyse one change for **one** Hole plugin: the `{repo}` repository at `{repo_path}`. Its sibling plugin
(`{sibling}`, `{sibling_path}`) implements the same behaviour on another platform; you may read it, never edit it.

## Request

{request}

## Inputs

{inputs}

(An analysis, a plan or a finished change of the sibling, when there is one. Treat it as the statement of the
*business* behaviour; its platform-specific parts — notes `> **IntelliJ:**` / `> **OpenIDEA:**`, platform-only
sections, its code — are context only.)

## Before you analyse

1. Read `{repo_path}/CLAUDE.md` and `{repo_path}/.claude/rules/adr.md`; they win over anything else you were given.
2. Read `{repo_path}/documentation/developer/index.md` and follow its reading order as far as the change needs.
3. Read `{repo_path}/documentation/developer/parity.md`.
4. Search `{repo_path}/documentation/adr/` for the touched area and read "Consequences & open follow-ups" of each hit.

## Write

`{repo_path}/documentation/analysis/{slug}.md` — the facts the developer needs to decide, **no implementation plan**:

1. **Business behaviour** — what the user sees and does, platform-free. When an input from the sibling exists, it must
   match it; any deviation is named and justified.
2. **Current state in this plugin** — the relevant code, specification sections and ADRs, with file paths.
3. **Platform facts** — what this platform allows, offers natively or forbids for the change (with the source:
   platform API, SDK at the pinned version, measured behaviour). Say explicitly if the platform already provides the
   behaviour (`native`) or cannot (`impossible`).
4. **Options** — each with its real advantages and costs; no strawmen.
5. **Parity** — the ledger row this change would add or flip.
6. **Open questions**.

Do not edit code, the specification or the ledger. Return the path and a five-line summary.
