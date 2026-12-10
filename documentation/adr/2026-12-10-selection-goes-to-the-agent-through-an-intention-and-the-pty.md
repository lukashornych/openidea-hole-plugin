---
title: A selection goes to the agent through an always-offered intention, a dialog of the file's window and a bracketed paste into the PTY
date: 2026-12-10
updated: 2026-12-10 10:30
status: accepted
kind: feature
issues: []
prs: []
areas: [crates/hole-core/src/note.rs, crates/hole-plugin/src/notes.rs, crates/hole-plugin/src/router/notes.rs, crates/hole-plugin/src/protocol.rs, web-src/src/session/note.ts, web-src/src/session/noteDelivery.ts, web-src/src/dialogs/SendNoteDialog.tsx, web-src/src/main.tsx, plugin.toml]
supersedes: []
superseded-by: []
relates: [2026-12-08-openidea-plugin-is-a-stateless-component-with-a-page-that-owns-the-sandboxes, 2026-12-09-pages-port-openidea-controls-and-draw-their-own-popups]
---

# A selection goes to the agent through an always-offered intention, a dialog of the file's window and a bracketed paste into the PTY

Selected lines of an editor reach the agent of a running sandbox as `path:first-last` plus a note. The user picks
*Hole: Send Selection to Sandbox…* from *Show Context Actions* (`⌥↵` / `Alt+Enter`, or the bulb). The Hole tool window
of the file's IDE window opens the *Send to Agent* dialog. *Send* types the text into the chosen agent's terminal as
one bracketed paste, followed by Enter.

## Why

Pointing an agent at code meant copying a path and line numbers into its terminal by hand. The plugin code is a
stateless component, and only the tool window page knows the sandboxes. An editor's provider call has 50 ms and no
window the plugin can use. These constraints left only a few ways in, and the obvious ones do not work.

## Options considered

### Entry point and delivery

| Option | Rejected because | Revisit if |
|---|---|---|
| **Intention (code action without a kind), lazily resolved** (chosen) | — | — |
| Floating button at the mouse after a selection | No such contribution; plugin popups open centred. | OpenIDEA adds anchored popups. |
| Context-menu entry (`editor.context`) and shortcut | Works, but the developer finds the context menu too far, and ⌥↵ needs no free key. | One manifest line adds it if wanted. |
| Hover card on an invisible decoration over the selection | Appears only on hover; needs the `events` capability and a call per caret move; invisibility and conflicts with LSP hovers unproven. | — |
| Overlay button at a fixed anchor (`when = "editorHasSelection"`) | Nine fixed anchors, none at the selection; unproven that the click lands before the key turns false. | — |
| Button in the Hole tool window | Far from the code; the tool window must be visible. | — |
| Editor panel with a button | A permanent column on every editor for one button. | — |
| Git diff viewer | Its context menu has no plugin entries, and a command's editor context is never a diff pane (`DiffEditor.tsx`, `points.tsx` at `v0.1.58` and `main`). | OpenIDEA offers plugin actions in the diff viewer. |
| Claude Code Channels | Research preview behind `--dangerously-load-development-channels`, an Owner switch on Team/Enterprise and a server inside the sandbox; Claude acts on an event the user never saw in its input. | Channels become stable and visible in the input. |
| `codex queue` from the host | SQLite in `CODEX_HOME` written by host and container through a bind mount (a VM share on macOS) is unsafe; unknown whether a running TUI reads it; Codex only. | — |
| "Insert only" (paste without Enter) | The developer wants the note sent at once. | — |

### When the intention is offered

#### Always, for every non-empty selection (chosen)

- **Pros:** no state and no host call at all in `code_actions`. The action never appears or disappears behind the
  user's back.
- **Cons:** the bulb lights on every selection, even without a sandbox. The tool window decides in the dialog: with
  no running agent it says so and *Send* is disabled.

#### Only when a tool window reports a running agent (implemented first, then dropped)

The tool window pages wrote `{ token: { at, root } }` to storage when "has a running agent tab" changed, and renewed
it every 60 s. `code_actions` matched the file to a fresh root (entries expired after 3 minutes).

- **Pros:** the action showed only where it could send, and the report routed it by project.
- **Rejected because:** a page that vanished without a `pagehide` (crash, kill) kept the action listed for up to
  3 minutes, and the developer prefers an action that is always visible and cannot send over one that comes and goes.
  The extra request, the storage key and the expiry logic carried no other benefit once routing was solved otherwise
  (below).

### Which IDE window opens the dialog

#### The window of the file's project (chosen)

The resolve call adds `host::project_of(file)`'s root to the `noteRequested` event. Only the tool window whose own
project root matches opens the dialog. An IDE window holds one project, so this is the editor's window.

#### The window whose Hole tool window was used last (`page/active-window`, as *Start Favourite…*)

- **Rejected because:** with two IDE windows the dialog opened in the wrong one. The developer reported this as a
  problem. It remains only as the fallback for a file outside every open project.

## Decision

The intention is always offered, its pick is routed by the file's project, and the note is typed into the PTY. This
is the one path that works within the platform at `v0.1.58`:

- `code_actions` must answer in 50 ms on every caret move. A call past 500 ms traps the instance, which ends every
  sandbox.
- `resolve_code_action` gets the editor's window only for prompts (`action_prompt_client` in `ide-plugin`), so
  `reveal_view` fails there, while `post_view_message`, storage and `project_of` work.
- Typing into the PTY reaches every agent without anything installed in the sandbox.

If OpenIDEA lets a resolve call reveal a view in the editor's window, the hop through the tool window could go: the
code would open the dialog directly.

## Key technical details

- **The offer:** `crates/hole-plugin/src/notes.rs` declares the provider for `"*"` and uses no kind, so the bulb lights
  and the action stays out of every `only=[…]` query (quick fixes, *Refactor This*, actions on save). `code_actions`
  must stay free of host calls and must never read `doc.text`.
- **The flow:**
  1. On a pick, `resolve_code_action` posts `noteRequested { projectRoot, origin, reference }` and returns `Cancelled`,
     which is silent in the editor.
  2. The matching tool window opens `send-note` with its running agent tabs.
  3. *Send* goes through the code as `sendNote` and comes back to the tool window as an event.
  4. `NoteDelivery.deliver` (`web-src/src/session/noteDelivery.ts`) types the text.
- **The text:** `session/note.ts` composes it at delivery time: the path relative to the tab's project directory, the
  note under it, and control characters other than LF and TAB stripped. An ESC could end the bracketed paste early,
  and the rest would arrive as keys followed by Enter.
- **Delivery checks:**
  - It types only when the program asked for bracketed paste. A tab is *running* before the agent's input exists.
  - The Enter follows after 50 ms, and only when the tab still runs the same instance.
- **Never quoted:** the note and the path appear in no log and no error reply. A malformed `sendNote` gets a generic
  error.
- **Limits:**
  - The note is capped at 8 Ki UTF-16 units (`NOTE_MAX_UTF16`). The page PTY buffers 64 Ki units for a program that
    does not read, so two notes into a busy agent must stay far below it.
  - Paths are capped at 4,096 bytes.

## Verification

- `cargo test`:
  - `hole_core::note`: the line maths;
  - `notes.rs`: the offer without any capability, and routing by project root, by another open project and by the
    window used last;
  - `router/tests.rs` `send_note_…`: refusals that never quote the note, and the 8 Ki boundary with an astral
    character;
  - protocol fixtures shared with the page.
- vitest: `note.test.ts`, `noteDelivery.test.ts` (origin and root checks, refusals, no Enter after a restart) and
  `dialogs.test.tsx` (focus, a single send under a repeated shortcut, no agent).
- Manual test by the developer in OpenIDEA on macOS with Claude Code in a sandbox:
  - the paste with Enter submits;
  - the dialog opens in the file's window;
  - the note field was clipped at the first manifest height of 360 px; it now fills the dialog (420 px).

## Consequences & open follow-ups

- The bulb lights on every selection in every file.
- **Picking the action does nothing in two cases:**
  - the Hole tool window of the file's window has not been opened since the IDE started;
  - for a file outside every open project, the window used last has since been closed.
- A note whose tab ended before delivery, or whose agent was not ready, is lost, because the dialog has already
  closed. Text already typed in the agent's input goes out with the note.
- While the code runs a long call (`hole list`, `prepareStart`), a provider answer is dropped and the action is
  missing for a moment.
- Every editor's first provider call now activates the plugin (`platform.md`).
- Not verified: caret moves in a multi-MB file, files without a language server, Codex as the receiving agent.

## Related work

- [2026-12-08 — stateless component with a page that owns the sandboxes](2026-12-08-openidea-plugin-is-a-stateless-component-with-a-page-that-owns-the-sandboxes.md):
  why the code cannot know the tabs, and why the tool window types the note.
- [2026-12-09 — pages port OpenIDEA controls](2026-12-09-pages-port-openidea-controls-and-draw-their-own-popups.md):
  the dialog follows its kit (no page Cancel; the IDE draws Close).

## Timeline

- **2026-12-09** — analysis of the entry points; plan reviewed.
- **2026-12-10** — implemented with the storage heartbeat. Changed to an always-offered intention, then to routing by
  the file's project. Dialog height fixed after the developer's test. Committed on `dev`.
