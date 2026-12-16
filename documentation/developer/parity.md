# Parity of the IntelliJ and the OpenIDEA plugin

> This file is **identical** in `jetbrains-ide-hole-plugin` and `openidea-hole-plugin`; whoever changes it writes
> both copies (the `twin` skill does). It lists the **feature-level** differences between the plugins and why.
> Smaller, paragraph-level differences live only in the platform notes of the specifications
> (`> **IntelliJ:** …` / `> **OpenIDEA:** …`).

Statuses:

- `yes` — implemented;
- `missing` — business behaviour the plugin does not have yet: **to port**;
- `native` — the IDE provides it, the plugin builds nothing;
- `impossible` — the platform does not allow it (the specification's platform note says why).

Business behaviour both plugins have is not listed: porting a feature removes its row.

Sections refer to `documentation/developer/specification.md` of the plugin that has the feature.

## Business behaviour not in both plugins

| Feature | Specification | IntelliJ | OpenIDEA | Note |
|---|---|---|---|---|
| IDE commands *Hole: New Sandbox…* and *Hole: Start Favourite…* (Search Everywhere, Keymap) | *Hole tool window* (empty state) | missing | yes | |
| Builtin agent variables (`hole start --env`, Hole 2.9.0) | *Hole communication* | yes | missing | `CLAUDE_CODE_DISABLE_MOUSE_CLICKS=1` for Claude: a clicked path is handled by the plugin's link, not Claude's side pane |

## Platform compensations — never ported

Behaviour one plugin builds because its platform lacks what the other IDE offers natively.

| Feature | Specification | IntelliJ | OpenIDEA | Note |
|---|---|---|---|---|
| Web links in the sandbox output | *Web links* | native | yes | the IntelliJ terminal links URLs |
| Opening files outside the IDE project in the system editor | *Opening files* | native | yes | OpenIDEA opens only project files in its editors |
| Terminal keys (`Shift+Enter`, macOS line and word keys) and the find bar | *Sandbox tab body* | native | yes | the IntelliJ terminal has them |
| Filter fields in the favourites, location and session popups | *Hole tool window*, *Agent sessions* | native | yes | IntelliJ popups have speed search |
| Split panes drawn by the page | *Hole tool window* (Panes) | native | yes | IntelliJ uses the IDE's tool window split |

## Platform limits — impossible on one side

| Feature | Specification | IntelliJ | OpenIDEA | Note |
|---|---|---|---|---|
| *Stopping for N s* and **Force Stop** (SIGINT, then SIGKILL to the process group) | *Sandbox lifecycle* | yes | impossible | OpenIDEA plugins cannot send signals; a stop ends the terminal |
| Shell environment read anew before every start (`$SHELL -l -i -c`) | *Hole communication* | yes | impossible | no shell under a pinned permission; OpenIDEA adds the login-shell variables the IDE read (`printenv`), *File › Reload Environment* refreshes them |
| Non-modal Network and Libraries windows | *Runtime network*, *Libraries* | yes | impossible | OpenIDEA plugins have only modal dialogs |
| Settings edits through IDE documents (undo, unsaved edits kept) | *Runtime network*, *Libraries* | yes | impossible | no document API for plugins |
| Favourites shared through `.idea/hole.xml` and roamed by Settings Sync | *Edit Favourites dialog* | yes | impossible | plugin key-value storage only |
| More than 8 sandboxes per IDE window | *Hole tool window* | yes | impossible | the IDE's limit of terminals per plugin and window |
| *Send to Hole…* in the diff viewer (the side of the file on the disk) and in the Changes view | *Send from the diff viewer and the Changes view* | yes | impossible | OpenIDEA's diff panes take no plugin menu entries, a command's editor is never a diff pane, and there is no menu point for the files of the commit view |
| Send button in the IDE's floating selection toolbar, shown while an agent runs | *Send button at the selection* | yes | impossible | OpenIDEA editors take no plugin toolbar or button at the selection: plugin popups open centred, overlay buttons have fixed anchors |
