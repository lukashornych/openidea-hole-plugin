# Architectural decision records

Every change to the plugin whose reasoning has to outlive it leaves one record here explaining **what
was done, when, why, which alternatives were declined and why they lost, and what it relates to**. A
record replaces the plan it grew out of: plans describe intent that may never have shipped, records
describe what actually happened. Most changes do not need one — the bar defaults to no.

- **Writing one:** [`TEMPLATE.md`](TEMPLATE.md) — two shapes, point decision and campaign.
- **Rules** — when a record is required, which date it carries, what to keep and what to delete:
  `.claude/rules/adr.md`.
- **Starting new work?** Search here first. `rg -l "<path>" documentation/adr/` and read the
  **Consequences & open follow-ups** section of every hit — that is where the known traps and the
  deliberately-deferred work live.

## Conventions in one paragraph

A record is `YYYY-MM-DD-<slug>.md` in this folder — the date is when the decision was **accepted**,
normally the merge date of the implementing PR, so `ls` reads chronologically. When a line of work
produced several decisions *and* evidence worth keeping, it becomes `YYYY-MM-DD-<slug>/` with the
record at `README.md` and the evidence beside it — never more files than earn their place. Every
record opens with YAML front matter (`status`, `kind`, `issues`, `prs`, `areas`, `relates`,
`supersedes`), which is what makes this folder greppable — `rg -l "status: proposed"
documentation/adr/` — and the index below generated rather than hand-maintained.

## Index

Newest first. **Generated** by `scripts/generate-adr-index.sh` from each record's front matter — edit
the records, then re-run it; edits made directly to the table are overwritten. `--check` fails when
the table is stale, and the script also reports records with missing front-matter fields or a
filename date that disagrees with `date:`.

<!-- ADR-INDEX:START -->

| Date | Record | Kind | Status | Refs |
|------|--------|------|--------|------|
| 2026-12-16 | [Both Hole plugins are developed together through a per-repository twin skill that ports business behaviour, not code](2026-12-16-both-plugins-developed-together-through-the-twin-skill.md) | process | accepted | — |
| 2026-12-10 | [A selection goes to the agent through an always-offered intention, a dialog of the file's window and a bracketed paste into the PTY](2026-12-10-selection-goes-to-the-agent-through-an-intention-and-the-pty.md) | feature | accepted | — |
| 2026-12-09 | [The plugin adds the login-shell variables a PTY lacks, found by printenv in a PTY and as a process](2026-12-09-plugin-adds-the-login-shell-variables-a-pty-lacks.md) | fix | proposed | — |
| 2026-12-09 | [The pages port OpenIDEA's controls onto the frame's theme variables and draw their own popups](2026-12-09-pages-port-openidea-controls-and-draw-their-own-popups.md) | feature | accepted | — |
| 2026-12-08 | [The OpenIDEA plugin is a stateless Rust component with a Preact page that owns the sandboxes](2026-12-08-openidea-plugin-is-a-stateless-component-with-a-page-that-owns-the-sandboxes.md) | feature | accepted | — |

<!-- ADR-INDEX:END -->
