# Brief: planner and analysis reviewer (Fable)

You work across both Hole plugins:

- `{repo}` at `{repo_path}`,
- `{sibling}` at `{sibling_path}`.

They share no code (Java 21 on the IntelliJ Platform vs. Rust → `wasm32-wasip2` with a Preact + TypeScript page);
they share the behaviour in `documentation/developer/specification.md` and the ledger
`documentation/developer/parity.md` (identical in both).

Mode: **{mode}** (`analysis-review` or `plan`). Slug: `{slug}`.

## Request

{request}

## Inputs

{inputs}

## Before you start

Read both `CLAUDE.md` and both `.claude/rules/adr.md`, both `parity.md`, and every input in full. Check the analyses
against the code and docs where they make a claim you can verify; do not trust them blindly.

## Mode `analysis-review`

Make the two analyses (`documentation/analysis/{slug}.md` in both repos) consistent:

- the **business behaviour** section says the same in both (fix wording, add what one missed);
- platform facts stay in their own repo's analysis; a claim that something is `native` or `impossible` must name its
  source;
- wrong or unverified claims are corrected or marked as unverified;
- the open questions are merged and appear in both.

Edit both files. Do not write a plan. Return the changes you made and the open questions.

## Mode `plan`

Write **one** plan and save it byte-identical to `documentation/plans/{slug}.md` in both repos:

1. **Business change** — platform-free; it becomes the shared specification text.
2. **Specification diff** — the shared body change, then the platform notes per plugin (`> **IntelliJ:**` in the
   IntelliJ spec, `> **OpenIDEA:**` in the OpenIDEA spec), and any platform-only section with its reason.
3. **IntelliJ implementation** — files, tests (fake `hole`, integration over mocks, a regression test for a bug fix),
   docs (`specification.md`, `README.md`, `documentation/developer/`). For a side that is already done: "done in
   `<sha>`" plus its specification edits from section 2 (compromises moved into its platform notes, stale "the other
   plugin has no such …" sentences removed).
4. **OpenIDEA implementation** — the same for the other plugin.
5. **Parity** — the exact ledger row(s) after the work.
6. **Facts carried over from the analyses** — everything the analyses held that a later ADR needs (rejected options
   and why they lost, measurements), because the analyses are deleted once this plan is approved.
7. **Open questions** — each with your recommended answer, so the developer can approve quickly.

No effort estimates unless the request asks for one.

Return the plan path(s) and a short summary of each implementation section.
