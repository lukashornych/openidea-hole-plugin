# Specification

An [OpenIDEA](https://github.com/l0ng-ai/openidea) plugin for managing [Hole](https://github.com/lukashornych/hole)
sandboxes. The plugin provides a convenient way to create, manage, and switch between sandboxes directly from within
the IDE. It is a more convenient alternative to launching Hole manually in the built-in Terminal tool window.

> **OpenIDEA:** this specification started as a copy of the IntelliJ plugin's
> (`$OSS_PROJECT_PATH/jetbrains-ide-hole-plugin/documentation/developer/specification.md`). Everything not marked is
> the same behaviour. A paragraph that differs is followed by a note like this one; a part that does not exist here is
> replaced by a *Not in OpenIDEA* note. The platform facts behind the notes are in [platform](platform.md). What one
> plugin has and the other does not, and why, is listed in [parity](parity.md).
>
> Words of the IntelliJ text that stay: a *balloon* is an OpenIDEA notification, the *status bar* message is a status
> bar item of the window, an *IDE editor* is an OpenIDEA editor tab, and *Settings › Tools › Hole* is the plugin's own
> settings page (*Settings › Plugins › Hole*).

This document is the source of truth for the plugin's behaviour; every behaviour change updates it in the same change.
How the behaviour is implemented is described in [architecture](architecture.md).

Related documents:

- [Hole README](https://github.com/lukashornych/hole#readme) – the Hole CLI contract the plugin relies on, in particular
  `--instance-id`, the [machine-readable list](https://github.com/lukashornych/hole#machine-readable-list)
  (`hole list --json`), [stopping a sandbox from another program](https://github.com/lukashornych/hole#stopping-a-sandbox-from-another-program)
  and `hole modify` (all in Hole 2.6.0, the minimum version the plugin supports), and the
  [machine-readable settings](https://github.com/lukashornych/hole#machine-readable-settings)
  (`hole settings resolve`, Hole 2.8.0, used when available).
- [platform](platform.md) – what OpenIDEA allows and where it differs from the IntelliJ Platform.

## GUI

### Hole tool window

The plugin adds a bottom tool window named **Hole**, similar to the built-in Terminal tool window, with a tabbed view.
Each tab is a single running sandbox.

> **OpenIDEA:** the tool window is the plugin's web page (`header = "none"`); the page draws the tab strip, the
> header and the terminals itself; the tab strip of the top-left pane starts with the tool window's name, *Hole*, as
> the IDE's own tool windows show theirs. At most **8** sandboxes run per IDE window (the IDE's limit of terminals per
> plugin and window); starting a 9th shows *At most 8 sandboxes can run in one window.* and starts nothing. Hiding the
> tool window keeps the sandboxes; moving it to another side, reloading or updating the plugin, changing its permissions,
> switching the window's project or reloading the page ends all of them (see [Known limitations](#known-limitations)).

**Tab title** is `agent[:profile] · <agent title>`, where *agent title* is the terminal title the agent sets through the
OSC 0/2 escape sequence (for example Claude Code's `✳ Fix EntityIndexTest`). Until the agent sets a title, or for
agents that never set one, the project folder name is shown instead (plain text). Each tab also shows:

- a status dot: amber = starting, green = running, red = stopping,
- a bug icon when the sandbox runs in debug shell mode,
- a tooltip with the instance ID and the absolute project path.

> **OpenIDEA:** red is shown only while `hole list` reports the instance as stopping and its terminal is still
> running (e.g. after `/exit`, while Hole tears down). A stop requested by the plugin ends the terminal at once, so the
> tab closes instead (see [Sandbox lifecycle](#sandbox-lifecycle)).

**Tab action** at the end of the tab strip: `+` (*New Sandbox or Favourite*) opens the favourites popup underneath
it with:

- *New Sandbox…* (opens the **New Sandbox** dialog),
- favourites grouped into *This project* and *All projects* (a labelled separator each), each with its agent (`agent`
  or `agent:profile`) in grey; clicking a favourite starts it (see [Starting a favourite](#starting-a-favourite)),
  **Shift+click** (or Shift+Enter) starts it in debug shell mode; the popup shows this hint,
- *Edit Favourites…* (below a separator when there are favourites).

> **OpenIDEA:** the popup is drawn by the tool window page (an IDE popup dialog cannot be placed under `+` and keeps
> its manifest size). Its content and keys are the same, and it has a filter field on top: typing filters the
> favourites by name and agent, and *New Sandbox…* and *Edit Favourites…* are hidden while it filters. The arrow
> keys move the selection; Escape, a click outside it or switching to another window closes it, and `+` again too.
> The focus then goes back to the terminal. In a short tool window the list scrolls.

**Panes.** The tool window can be split into panes that show sandbox tabs side by side: *Split Right* / *Split Down* /
*Unsplit* in the tab context menu (*Split* only for a pane with more than one tab), or dragging a tab to an edge of the
window or between the tabs of another pane. Panes can be nested. A pane holds whole, already running sandboxes; moving
a tab does not touch its sandbox (no stop, no restart, the terminal keeps its session). Every pane has its own `+`.
Everything in this document applies to a tab in any pane: closing it stops the sandbox, an exited tab stays with
*Exited with code N*, restart, the Docker pill and the Network window work as in an unsplit window. A pane whose last
tab closes disappears. A sandbox that ends while its tab is being dragged closes its tab once the tab is dropped. The
split is not kept after an IDE restart (sandboxes are not either).

> **OpenIDEA:** plugin views cannot use the IDE's tool window split, so the panes are drawn inside the page; the
> IntelliJ registry key that turns the split off does not exist. The context menu is the page's own (right-click on a
> tab: *Split Right*, *Split Down*, *Unsplit*, *Close*); *Unsplit* merges the tab's pane into its neighbour. A tab is
> dragged with the mouse (pressed and moved a few pixels; Escape cancels); dragged over a pane it shows a bar at the
> edge it would split (the outer 30 % of the pane; dropping on a pane's outer
> edge is dropping on the window's edge there), elsewhere in the pane or on its tab strip it joins that pane. The
> dividers between panes can be dragged (no pane below 10 %); a new split or a closed pane shares the space equally
> again. The tab of the tool window that is selected is shown in bold among the tabs the panes show. A dropped tab is
> selected. A sandbox that ends while its tab is dragged closes its tab at once (the drag then ends). A `+` decides
> where only the next start opens; when that start is cancelled or refused, or a tab is selected first, it no longer
> counts.

**Where a new sandbox opens:** in the pane whose `+` was clicked (also when the start goes through the
New Sandbox dialog, a favourite or the location popup opened from it); otherwise in the pane of the most recently
selected sandbox tab; otherwise in the first (left or top) pane. "Selected" means selecting a tab: clicking into the
terminal of a pane whose tab is already selected does not count.

**Selection after a close** is across panes: when a tab closes, the previously selected sandbox tab is selected again,
in whichever pane it is, and the pane that lost the tab shows its neighbour. Moving tabs between panes does not change
which tab counts as previously selected.

When no sandbox is running, the tool window shows an empty state: *No sandboxes are running*, a *New Sandbox…* link,
the grey hint *Shift+click starts in Debug Shell* and the favourites grouped into *This project* and *All projects*
(grey headers), each with its agent in grey (`claude`). Clicking a favourite starts it in agent mode (see
[Starting a favourite](#starting-a-favourite)), **Shift+click** starts it in debug shell mode (Shift must still be held
when the mouse button is released). At most **5** favourites are listed (project ones first), because a bottom tool
window is short and the empty state does not scroll; the hint takes the place of the empty line above the favourites,
so it adds no height. When there are more favourites, a *More…* link opens the favourites popup. The last line is
*Edit Favourites…*. When Hole cannot start (missing or too old), the favourites are grey text, the reason follows
them, and an empty line replaces the hint. Without favourites only *New Sandbox…* and *Edit Favourites…* are shown.
The empty state follows saved favourites at once.

> **OpenIDEA:** the empty state is laid out as a page: the title *Hole*, *No sandboxes are running* in grey,
> **New Sandbox…** (the default button) and **Edit Favourites…** as buttons, and the favourites in a list like the
> favourites popup's (the *This project* / *All projects* separators, the agent in grey, *More…* as its last row,
> the Shift hint below it). The limit of five stays.
>
> **OpenIDEA:** "at once" holds in the window where the favourites were saved. The Hole tool windows of other IDE
> windows reload the favourites when they become visible or get the focus.
>
> Without favourites, when Hole cannot start, the reason is shown above *Edit Favourites…*. *Hole: New Sandbox…* and
> *Hole: Start Favourite…* are commands of the IDE (Search Everywhere, Keymap); they bring the tool window to the
> front and open the dialog or the favourites popup (centred in the tool window). With several IDE windows, the
> favourites popup opens in the Hole tool window used last. *More…* opens the popup under the link.

### Starting a favourite

A favourite may store a **project path** (see [Edit Favourites dialog](#edit-favourites-dialog)). When it does, the
favourite starts there at once: a relative path against the IDE project root (`.` is the root itself), `~` against
the home directory of the user's shell; no git listing and no popup. When the stored path is not a directory on this
machine (e.g. the folder was moved or deleted), a warning balloon says *The project path '<path>' of favourite
'<name>' does not exist; choose where to start.* and the location popup below opens instead.

> **OpenIDEA:** the example changed: favourites are not roamed by Settings Sync here (see
> [Edit Favourites dialog](#edit-favourites-dialog)).

A favourite without a stored path always opens the popup *Start '<name>' in*, also without worktrees, outside git, or
when `git` fails. It is built in the background, anew for every start, and lists from top to bottom:

> **OpenIDEA:** "(every favourite of older versions)" is left out: there are no older versions. `git` also "fails"
> when the optional `process:git` permission is not granted.

1. **Project root** – first and selected, with the absolute project root in grey; starts in `.`.
2. A separator **Worktrees**, then every other non-bare worktree of the IDE project root
   (`git worktree list --porcelain`) with its branch (the folder name when detached) and its absolute path in grey; the
   worktree the project root lies in is not listed again. Omitted when there is no other worktree.
3. A separator **External**:
   - **Open External Folder…** (folder icon) – a folder chooser *Start '<name>' in Folder*; choosing a folder starts
     the favourite there (its absolute path) and records it as a recent external folder; *Cancel* starts nothing.
   - Up to **10 recent external folders**, most recent first: the folder name, its absolute path in grey, and an inline
     **X** (*Remove from Recent Folders*). Choosing a row starts the favourite there and moves the folder to the top.
     The X forgets the folder and removes the row; the popup stays open. A folder that no longer exists stays listed
     with *(not found)* after its path (an unmounted volume may come back); choosing it shows the error balloon *The
     folder <path> no longer exists.* and starts nothing.

> **OpenIDEA:** the X removes the row in place instead of closing and reopening the popup (the popup is the plugin's
> page). The plugin can check only folders it may read (inside the IDE project or under its `fs.read` permissions);
> other folders get no *(not found)* mark: choosing a missing one fails in Hole, and its error is shown as for any
> failed start.

Speed search filters all rows; **Escape** cancels the start. The popup opens centred in the IDE window, also for the
start page. Only the *External* section records folders (not the New Sandbox dialog). The recent folders are global
for the IDE, compared by their normalised absolute path, and stored in the plugin's storage on this machine (the paths
are specific to the machine); the 11th falls off the end.

> **OpenIDEA:** the popup is drawn by the tool window page, centred in the tool window, titled *Start '<name>' in*
> above a filter field; it closes like the favourites popup. *Open External Folder…* closes it before the folder
> chooser opens. The recent folders are in the plugin's key-value storage instead of `options/hole.xml`.

The mode is decided by the click on the favourite: a Shift+click starts the chosen location in Debug Shell (the popup
shows *Debug Shell*), and Shift in the location popup is not read. A worktree starts at its top level, also when the
IDE project is a sub-directory of the repository (no sub-directory mapping). Restart and the staged pill changes keep
the chosen location.

Once the location is known, a favourite start goes on like a start from the New Sandbox dialog: with Hole 2.8.0 or
newer, settings Hole refuses are reported before a tab opens (see [Hole communication](#hole-communication)), and for
Claude Code and Codex the [session popup](#agent-sessions) may ask which session to continue.

### Sandbox tab body

The tab body has a small header and, below it, the interactive terminal with the Hole sandbox output.

Hole's own interactive prompts (e.g. `Update agents now? [Y/n/s]`, project trust) are left in the terminal for the
user to answer. The plugin does not intercept them.

**`Escape`** in a sandbox terminal always goes to the program (e.g. interrupts Claude Code); it does not move the focus
to the editor as in other tool windows. Only in the find bar does it close the bar instead (see *Find* below).

**Keys in the terminal**, as in OpenIDEA's own Terminal:

- **`Shift+Enter`** sends `Esc` + `Return`, as `⌥↵` / `Alt+Enter` does: a new line in Claude Code's and Codex's prompt
  instead of a submit (in a debug shell it is readline's Meta+Return, not a run of the line);
- on macOS, **`⌘←` / `⌘→`** move to the start / end of the line (`Ctrl+A` / `Ctrl+E`), **`⌘⌫`** deletes to its start
  (`Ctrl+U`), **`⌥←` / `⌥→`** move by a word (`Esc b` / `Esc f`) and **`⌥⌫`** deletes the word before (`Ctrl+W`);
  with `Shift` these keys stay as they were;
- on macOS, **`⌘F`** opens the find bar. Windows and Linux have no key for it (`Ctrl+F` stays with the program); every
  OS has **Find in Terminal** in the tab's context menu.

**Find.** The find bar searches the tab's scrollback; it sits at the top right of the tab's terminal. Opening it
focuses its field (the text selected) and, when the bar was closed, takes a one-line terminal selection as the query.
It highlights every match while typing (up to 2000 highlighted) and shows `3/12` or `0 results` (the field then
marked). `Enter` / `F3` / `⌘G` (`Ctrl+G`) go to the next match, with `Shift` to the previous one, as do the ↓ / ↑
buttons; **Match Case**, **Words** and **Regex** toggle with their buttons or `⌥C` / `⌥W` / `⌥X` (`Alt+C/W/X`). `⌘F` in
the bar selects the query again. `Escape` or × closes it, removes the highlights and gives the keys back to the
terminal. The bar is one per tool window: it closes when its tab is no longer the one its pane shows, the tab closes,
or its program starts again; it stays open when the focus goes elsewhere. While the program draws in the terminal's
alternate screen, which has no scrollback (Claude Code does: it keeps what was scrolled away itself and redraws it
when scrolled), the bar notes *Only the visible screen: the program keeps its history itself*. The query and the toggles stay for the next
time.

> **OpenIDEA:** the sentence on the Terminal plugin's "Move focus to the editor with Escape" setting is left out: the
> terminal is the plugin's own (xterm.js), and Escape in the focused page stays with it.

The **header** shows, in this order:

- the **Project**, by the git checkout the sandbox's project directory lies in (the absolute path is in the tooltip):
  - `main` — the main worktree of the IDE project's repository,
  - `app-worktrees/fix (worktree)` — a linked worktree of the IDE project's repository (parent and project folder),
  - `tools/lib (external)` — the main worktree of another repository,
  - `tools-worktrees/fix (external worktree)` — a linked worktree of another repository.

  The repository is the IDE project's when the IDE project root lies in one of its worktrees (so an IDE opened in a
  linked worktree still shows `main` for the main one). The checkout is decided once per tab by
  `git worktree list --porcelain` in the background; until then, and when the folder is not in a git repository or
  git is missing, not permitted (`process:git`) or fails, the project folder name is shown,
- a *Debug Shell* pill for debug runs,
- the **Network** mode: a yellow `RESTRICTED` pill by default, a red `UNRESTRICTED` pill when the sandbox was started
  with `-u` (`flags.unrestricted` of `hole list`); while the sandbox runs, clicking the pill **stages** unrestricted
  network toggled for the next restart (see *Staged changes* below; the favourite is not changed). The allow list
  itself is shown only in the *Network…* window,
- whether the Docker-in-Docker sidecar is enabled (`ON` in green / `NO`); while the sandbox runs, clicking the pill stages
  Docker-in-Docker toggled (see *Staged changes* below; the favourite it was started from is not changed),
- a small toolbar at the right end with **Apply** (shown with its text, only while changes are staged and the sandbox
  runs or has exited; tooltip *Restart the sandbox with the staged changes*), **Sandbox Information** (an outlined
  *i*, opening a dialog with the instance ID, copyable), **Restart** (enabled while the sandbox runs or has exited), **Network…** and
  **Libraries…** (both enabled only while the sandbox runs), and last a **Settings Files** gear (enabled once Hole
  has reported the instance).

> **OpenIDEA:** `git` needs the optional `process:git` permission; without it the folder name is shown. The toolbar
> shows icons as the IntelliJ plugin does (an outlined *i*, a circular arrow, a globe, a library, a gear), each with
> its name as the tooltip; only *Apply* shows its text. The Network and Docker pills are chips that show a hover
> background while they can be clicked.

A click on the **Settings Files** gear opens a small popup titled with the `hole list` labels (e.g. *Settings used:
global(~/.hole/settings.json)+project*, overrides as `project(<path>)`, `none` without settings files) with two items,
**Global** and **Project**; a file not used by this sandbox (missing, or created after the start) reads *Global (not
used; restart to apply after creating it)*. Choosing an item runs `hole settings get global` / `hole settings get
project <sandbox project path>` in the background and opens the file (see [Opening files](#opening-files)); when Hole
reports that it does not exist, the plugin asks *The project settings file … does not exist. Create it from Hole's
template?* and runs `hole settings create …` (a file created meanwhile is simply opened). Other failures (e.g. a
relative `HOLE_SETTINGS_FILE`) end in a balloon with Hole's message. A worktree sandbox opens its worktree's file.

> **OpenIDEA:** only a file inside the IDE project opens in an IDE editor; the global file and a project file
> outside the IDE project open in the system editor (see [Opening files](#opening-files)).

> **OpenIDEA:** the question to create a missing file, like every question shown while sandboxes run, is drawn in the
> tool window itself (an IDE prompt would hold up the plugin, the poll of every sandbox included). The information
> dialog's **Copy** needs the optional `clipboard` permission; without it the dialog says *Copying is not permitted.*
> and the ID can still be selected in its field. *Network…* and *Libraries…* appear with their dialogs.

The instance ID (in the information dialog) is known from the start (the plugin chooses it). The header fields (the
project first) are rendered lazily, with skeleton placeholders until Hole reports the instance. While a restart
prepares the new start, the header shows *Restarting for N s*.
After Hole has failed, the header shows *Exited with code N* with a **Close** button, and the toolbar's **Restart**
starts it again; the Network and Docker pills stay plain labels then.

> **OpenIDEA:** no *Stopping for N s* and no **Force Stop**: a stop ends the terminal at once (the IDE sends SIGHUP to
> the process group of `hole start` and SIGKILL 1.5 s later), and Hole's watchdog finishes the teardown in the
> background. See [Hole communication](#hole-communication).

**Staged changes.** A click on the Network or Docker pill of a running sandbox neither asks nor restarts: the pill
shows the **target** value (e.g. Docker `ON` while the sandbox runs without it) with a small warning icon left of the
text, and **Apply** appears in the toolbar. The tooltip of a staged pill reads *Not applied: the sandbox runs with
Docker-in-Docker off. Apply restarts it with Docker-in-Docker on. Click again to undo.* (likewise *unrestricted
network on/off*); an unstaged clickable pill reads *Click to turn Docker-in-Docker on (applies on restart)*. A second
click toggles back to the running value and removes the change; when nothing is left, Apply disappears. The staging
belongs to the tab and lives in memory only: it is not written to the favourite, it dies with the tab, it survives the
sandbox exiting with an error (the plain-label pills keep showing the staged target with the marker, and Apply stays),
and while a restart is pending (*Restarting for N s*) the pills keep showing the target. It is dropped once a new
process has started with the staged values; a restart that was refused (e.g. Hole refused the settings) keeps it.
**Every restart of the tab takes the staged changes**: Apply, the toolbar Restart, and the restart offered by the
Network and Libraries windows on close.

> **OpenIDEA:** the example of a refused restart changed: the plugin does not read the shell environment (see
> [Hole communication](#hole-communication)).

**Restart** of a running sandbox (Apply, toolbar, Network or Libraries window) always asks first: *Restart 'claude'
in 'my-project'? The agent session ends and a new sandbox starts in this tab.* — or, when the tab tracks the agent's
session ([Agent sessions](#agent-sessions)), *Restart 'claude' in 'my-project'? The sandbox restarts and the agent
continues its current session when it can.* —, naming the staged changes in the order of the pills (*Restart 'claude' in 'my-project' with unrestricted network disabled and Docker-in-Docker enabled? …*),
plus *N network entries added with 'hole modify' will be lost.* when `hole list` reports runtime entries. *Cancel*
keeps the staging. There is no *Do not ask again*. Restart of an exited sandbox (Apply or toolbar) asks nothing:
there is no agent session to lose. See [Sandbox lifecycle](#sandbox-lifecycle)
for what a restart does.

### Runtime network

**Network…** opens a modal dialog for the running sandbox, like Hole's `hole modify` TUI, headed
`Network · my-project · claude (k3x9a2)`. It closes when the sandbox restarts, stops or its tab closes. Three tabs:

> **OpenIDEA:** a **modal** dialog instead of a non-modal window (plugins have no non-modal windows); so there is no
> "one window per sandbox, brought to the front again". The dialog's title bar reads *Network*; the page names the
> sandbox in a grey line beside the tabs (`my-project · claude · k3x9a2`). The IDE draws the only Close (a button on
> macOS, the title bar's × elsewhere). Each tab's actions are a bar above its table, which alone scrolls: **Add…**,
> **Remove** and **Refresh** as icons with their names as tooltips; the Blocked tab keeps its text buttons there. It does not close by itself when the sandbox restarts, stops or its tab closes (the
> plugin cannot close a dialog): its actions then fail with *The sandbox is not running or still starting*. The
> restart offered on close is asked in the tool window, after the dialog has closed. The entries removed from the
> settings files are remembered per instance in the plugin's storage.

1. **Allowed** (`network.allow`): table *Entry* | *Source* (`settings`, `agent:<name>`, `runtime`) | *Saved in*
   (`global`, `project`, `global, project` or empty) with **Add…**, **Remove** and **Refresh** (see
   [Saved entries](#saved-entries)). In a sandbox started with `-u` it shows *Unrestricted network: everything is
   already allowed* and is read-only.
2. **Host gateway** (`network.hostGatewayDomains`): the same table and actions; it stays editable with `-u`, while
   the *Blocked* tab then shows nothing (nothing is blocked).
3. **Blocked** (`network.allow list-blocked`): *Name* | *Count* | *Last seen* (local time), newest first. **Allow**
   (`name:443,80`), **Allow on Ports…** (`name:`) and **Allow `*.parent`** (`*.<parent>:443,80`, only when the parent
   has at least two dots, like Hole's `WildcardFor`) open the Add input prefilled, so the entry is seen before it is
   applied; also in the context menu, double-click = Allow. After an add the list is reloaded (allowed names
   disappear).

The Add input takes one or more entries separated by spaces, with Hole's syntax hint (`example.com`,
`*.example.com:443,80`, `db.example.com:5432`). **Add** (in every tab, Allowed and Host gateway included) first opens a
popup under the button asking how long the entries stay:

1. **Only Until the Sandbox Stops** — the default (Enter); runtime entries only, as before.
2. **Also Save to Global Settings** — the runtime add, then the entries are appended to the setting's array
   (`network.allow` / `network.hostGatewayDomains`) of the global settings file.
3. **Also Save to Project Settings** — the same with the project settings file of the sandbox's project directory.
   The popup notes *Project settings: the next start asks you to trust the change*: Hole gates the `network.*` keys of
   a project file behind its trust prompt (or *Trust project settings*, `--trust-project`).

Escape closes the popup and keeps the input open. The file is saved only after Hole applied the runtime add (which
also validates the entries). Hole names the file (`hole settings get`); a missing one is created from Hole's template
(`hole settings create`) without another question. The entries go to the top-level setting, never into `profiles`;
entries already in the array are skipped, everything else in the file is kept (two-space indent, key order). The
change is written to the file directly; it cannot be undone in the IDE, and it is refused while an editor holds
unsaved changes of the file. The input closes once the save is done; the list then shows the entry with source
`runtime` (Hole reports it so until the sandbox restarts) and *Saved in* `global` / `project`. When saving fails (e.g.
the file is not valid JSON, or `network` is not an object), the input closes and the window shows *Allowed in this
sandbox, but not saved to the global settings: <reason>*; the runtime entries stay.

> **OpenIDEA:** no IDE document behind the edit, so no undo and no merging with unsaved editor edits. The global file
> is written under the optional `fs.write:~/.hole` permission, a project file inside the IDE project under
> `project.write`. A project file outside the IDE project (e.g. of a worktree or external sandbox) disables its *Also
> Save to …* item with the reason. A refused permission cannot be told in advance (the plugin API has no query for
> it): the save fails after the runtime add, and the window says *Allowed in this sandbox, but not saved to the …
> settings: the plugin may not write … (fs.write:~/.hole)* as for any other failed save. The popup and the Add input
> are drawn inside the dialog, and Escape closes them wherever the focus is.

#### Saved entries

Hole reports only that an entry comes from `settings`, not from which file. So on every load of the Allowed / Host
gateway list the plugin also asks Hole for both settings files (`hole settings get`, never creating one) and reads
their top-level setting, comparing entries in Hole's canonical form (host in lower case, ports sorted, `80,443` when
none are given: `Example.com` in a file matches the listed `example.com:80,443`). *Saved in* names the files holding
the entry; `profiles` and agent entries are not looked at. Unsaved editor changes of a file count (the IDE's file
reading prefers them); a file that is not valid JSON counts as empty.

> **OpenIDEA:** files are read with the IDE's file API (`fs.read:~/.hole` for the global file, `project.read` inside
> the IDE project), which returns an open editor's unsaved text. A file the plugin may not read counts as empty and
> the dialog says so.

**Remove** is enabled when every selected entry is `runtime` or saved in a settings file:

- Only runtime entries that are in no file: removed at once, no question (as before).
- Any entry in a settings file: one confirmation lists each entry and where it goes from (*this sandbox*, *the global
  settings file*, *the project settings file*). Then the runtime entries are removed (one `hole modify … remove`),
  then every matching value is removed from the top-level setting of each file. A failure shows *Not removed from the
  settings: <reason>* in the window.
- An entry in force from `settings` stays in the gateway until a restart. The restart is not asked right away, so
  several adds and removes can be made first: when the user closes the window (*Close*, Esc, the title bar) after at
  least one such removal, the usual **Restart Sandbox** confirmation appears once (the standard one, with no extra
  reason; the Remove confirmation already said that closing offers it). The window closed by the sandbox tab (stop,
  restart, exit) asks nothing. *Cancel* keeps the sandbox running: the entry stays listed until the restart with
  *Saved in* *removed — restart to apply* and, when selected, *Removed from the settings files — in force until the
  sandbox restarts* (the sandbox tab remembers these removals per instance, so a reopened window still marks them; a
  restart clears them). Selecting an entry in force from a file shows *From settings — Remove edits the settings
  file; closing this window offers a restart to apply it*.
- Entries in no file and not `runtime` cannot be removed: an agent's shows *From an agent — cannot be removed*; one
  from settings that is in neither file (a profile's, or one removed by hand while the sandbox runs) shows *From
  settings, but not in the top level of either file (a profile?) — edit the file*.
- **Profile sources** (Hole 2.8.0 or newer, sandbox started with a profile): on every load the window runs
  `hole settings resolve <agent:profile> <project>` with the sandbox's environment. An entry that is in the merged
  setting but in neither file's top level shows *Saved in* `profile '<profile>'` and, when selected, *From the profile
  '<profile>' (or a profile it extends) — edit the settings file*. `resolve` reads the files on disk while the window
  reads the editors' unsaved text: while a settings file has unsaved changes, a grey hint *Profile sources reflect the
  saved files* is shown (the window does not save the files). With an older Hole, or when Hole refuses the settings,
  the window behaves as without profile sources.

Unlike the TUI, **every confirmed add or remove is applied at once** (one `hole modify … add|remove v1 v2…` call, one
gateway apply); Hole cannot apply additions and removals together, so staging would not be atomic. The entry lists
load on open and after each change, the blocked list on open, on *Refresh* and after each add — never on a timer,
because `list-blocked` reads the gateway's whole log. All calls run in the background (30 s timeout) and disable the
actions while they run. Errors by Hole's exit code: 2 → Hole's message under the input, which stays open (e.g. a host
gateway conflict); 3 → *The sandbox is not running or still starting* (for a sandbox started by an older Hole with a
*Restart Sandbox* button); 4 → *The gateway did not apply the change; the previous allow list is still in force* with
Hole's message; anything else → Hole's message.

### Libraries

**Libraries…** opens a modal dialog for the sandbox, headed `Libraries · my-project · claude (k3x9a2)`, that
edits the top-level `libraries` of the global and project settings files (Hole cannot change the mounts of a running
sandbox, so every change applies on the next start). It closes when the sandbox restarts (a new instance) or its tab
closes, but it **stays open when the sandbox exits with an error**, so a library can be fixed before it is started
again.

> **OpenIDEA:** a **modal** dialog instead of a non-modal window, like [Runtime network](#runtime-network), with the
> same layout: the title bar *Libraries*, the sandbox in a grey line, the actions (**Add…**, **Remove**, **Edit…**,
> **Refresh**) as icons in a bar above the table. It stays open when the sandbox restarts or its tab closes. The snapshot of the files is kept per instance in the
> plugin's storage.

The table *Host path* | *Mount path* | *Access* (`read-only` / `read-write`) | *Source* lists:

- `global` / `project` — the top-level `libraries` of the settings files (unsaved editor changes count). Hole merges
  the two files per **literal** key: the same key in both is listed once as
  `project (overrides global)` with the merged value (two objects merge field by field, so a project entry without
  `readwrite` keeps a global `readwrite: true`; any other combination takes the project value). An entry that is not
  a string or an object with a `path` shows *(not a valid library value)*.
- `this start` — the `--library` values of the sandbox's start (New Sandbox or favourite; read-only here); a value
  without a mount path is mounted at its host path, like Hole does. The image paste folder is not listed.
- A host path that names the same directory as another row under a different key (`~/lib` and `/home/me/lib`,
  compared after `~` expansion, relative paths in the project directory, without `$VAR` expansion) is marked `⚠`;
  selecting it says *Same directory as … — Hole mounts only one of them*, or that the `--library` value of this start
  wins.
- `profile '<profile>'` (Hole 2.8.0 or newer, sandbox started with a profile) — merged `libraries` from
  `hole settings resolve` whose key is in neither file's top level, read-only (selecting one says *From the profile
  '<profile>' (or a profile it extends) — edit the settings file*). Resolved on every load with the sandbox's
  environment; while a settings file has unsaved changes a grey hint says *Profile sources reflect the saved files*.
- The git worktree links are **not** listed (with an older Hole neither are the profile's libraries); a grey note
  under the table says so. A file that cannot be read (not valid JSON, `libraries` not an object, not permitted)
  counts as empty and the window says why.

> **OpenIDEA:** the files are read and written as in [Runtime network](#runtime-network) (file API, permissions);
> "not permitted" is one more reason a file counts as empty.

The first time the window opens for a sandbox instance it remembers the files' libraries (the tab keeps this
snapshot per instance, so a reopened window still compares with it; a restart takes a new one). It is not taken
while a file cannot be read, so a repaired file does not show all its libraries as changed. Rows that differ
from it are marked *restart to apply* in *Source*; libraries that left the files stay listed as *removed — restart to
apply* (still mounted until the restart). Changes made in the files before the first opening are not marked.

Actions (all run in the background; the buttons are disabled meanwhile):

- **Add…** — an input drawn in the dialog with the host directory (folder chooser), the mount path (prefilled with the
  host path, Hole's `--library` default; the settings file needs it written out), *Read-write* and **Save to**
  *Global settings (every project)* or *Project settings*; the project choice notes *The next start asks you to trust
  the project's settings again* (Hole gates `libraries` of a project file behind its trust prompt, and any change of
  them asks again). The mount path must be absolute, in the sandbox home (`~/…`) or start with a variable (`$HOME/…`,
  expanded by Hole). In the background the host path must be an existing directory (not checked for a path with `$`,
  which Hole expands from its environment first, nor for a path the plugin may not read) and must not already be in
  the chosen file (also not under another key for the same directory); a failure is shown in the input, which stays
  open. A missing file is created from Hole's template (`hole settings create`) without another question. A read-only
  library is written in the shorthand `"~/lib": "/libs/lib"`, a read-write one as `{"path": "/libs/lib", "readwrite":
  true}`. The plugin does not check whether the global settings file would lie inside the library (Hole refuses that
  only for a `HOLE_SETTINGS_FILE` override and reports it in the tab).
- **Edit…** (or double-click) — the mount path and *Read-write* of a library of a file; a `project (overrides
  global)` row edits the project file. A shorthand stays a shorthand unless it becomes read-write; an object keeps
  its form and gets both `path` and `readwrite` written out (an explicit `false` is the only way to switch off a
  global `readwrite: true` from the project file). Saving without a change writes nothing.
- **Remove** — a confirmation names the file: *Remove ~/lib from the global settings file?* with *This affects every
  project.*, or for the project file the trust note (and *The global entry for it applies again.* for an override).
  `this start` rows and removed rows cannot be edited or removed.
- **Refresh** reloads both files.

> **OpenIDEA:** the Add and Edit inputs are drawn inside the Libraries dialog instead of separate dialogs. A host
> directory the plugin may not read (outside the IDE project and its `fs.read` permissions) is not checked; Hole
> skips a missing library with a warning at start.

Every change is written to the file directly (no IDE undo; refused while an editor holds unsaved changes of the file),
keeps everything else in the file (two-space indent, key order, untouched entries in their form) and never touches
`profiles`. When the user closes the window (*Close*, Esc, the title bar) after a change, the usual **Restart
Sandbox** confirmation appears once while the sandbox runs; *Cancel* keeps it running with the rows marked. Once the
sandbox has exited, no question is asked: the window shows *The sandbox has exited: press Restart in the sandbox
header to start it with the changed libraries.* The window closed by the sandbox tab asks nothing.

> **OpenIDEA:** no IDE document behind the edit, as in [Runtime network](#runtime-network).

*Libraries…* is enabled only while the sandbox runs; the EXITED flow above applies to a window opened while the
sandbox was running.

> **OpenIDEA:** an exited tab can already be restarted from its header (*Restart*), so the hint's Restart exists;
> enabling *Libraries…* for an exited tab is left for later, as in the IntelliJ plugin.

### Agent sessions

For **Claude Code** and **Codex**, the plugin can offer the agent's sessions of the location at start and let a
Restart continue the session the sandbox was running. It needs Hole 2.8.0 or newer (`hole settings resolve`) and a
`files.include` (or `libraries`) entry that brings the agent's folder from the host — e.g. `"~/.claude": "~/.claude"`
and `"~/.codex": "~/.codex"`; without one, sessions do not survive the sandbox and nothing is tracked.

**Where the sessions are.** From the resolved settings, by Hole's own rules: the agent's folder in the sandbox is
`~/.claude` / `~/.codex`, or `CLAUDE_CONFIG_DIR` / `CODEX_HOME` when `environment` sets it to a non-empty value
(`$VAR` and `$HOME` expanded like Hole does; a value that is not absolute then, or keeps an undefined variable, turns
tracking off). The host folder is the one the mount in effect puts there: of the
`files.include` and `libraries` entries (and the project mount) whose container path is that folder, a parent of it,
or a folder below it that still covers the sessions (`projects` for Claude, `sessions` for Codex), the longest wins;
a host path that does not exist mounts nothing. A profile that remaps the folder therefore lists that folder's
sessions. There are no folder settings in the plugin.

> **OpenIDEA:** the plugin reads the sessions under the optional `fs.read:~/.claude` / `fs.read:~/.codex`
> permissions. A host folder outside them (another `CLAUDE_CONFIG_DIR`, a profile's mount elsewhere) or a refused
> permission turns tracking off, with the reason in the tab: a dim line *Session tracking is off: …* above Hole's
> output (only when the user wants the agent tracked). `$VAR` in the settings is expanded with `HOME` only (the
> plugin has no other variable of the environment); a value with another variable turns tracking off. Each session
> file is read whole through the IDE (at most 16 MiB), not only its head: a longer transcript is neither offered nor
> continued by a Restart. The project directory is compared as the IDE gives its root, without resolving links.

**Consent.** Asked **once per agent type**, at the first start of that agent with Hole 2.8.0 or newer whose settings
mount the agent's folder (never in Debug Shell): *Track Claude Code sessions in Hole sandboxes?* with the reason —
the plugin reads the agent's session files to offer them at start, and adds a hook that reports the current session
so a Restart can continue it — for Codex also *Codex will ask you once to trust this hook.*, and that it can be
changed in the plugin's settings. Buttons **Track Sessions** / **Not Now**; both answers are stored, closing the
dialog counts as *Not Now* for this start and stores nothing. Either answer continues the same start. The settings
page has a group *Agent sessions* with *Track Claude Code sessions* and *Track Codex sessions* (disabled with
*Needs Hole 2.8.0 or newer.* when the last probe found an older Hole). The choices are stored in the plugin's settings
on this machine.

> **OpenIDEA:** the consent is a question drawn over the tool window; the settings page is the plugin's own
> (*Settings › Plugins › Hole*, `[contributes.settings]`) and a plugin cannot write its own settings, so each agent
> has a choice *Ask at the first start* (default) / *Track* / *Don't track* instead of a checkbox: *Track* and
> *Don't track* win over the answer to the question, which is stored in the plugin's storage and counts while the
> setting says *Ask*. The settings are not disabled with an older Hole (the page has no conditions on Hole); their
> description says *Needs Hole 2.8.0 or newer.*

**Older Hole.** With a Hole the plugin supports but without `resolve`, session tracking is off and no consent is
asked. Once per IDE run the tool window shows *Agent session tracking needs Hole 2.8.0 or newer. Run `hole update`.*
with **Don't show again** (stored) and **I have updated**, which probes Hole again and answers *Session tracking will
be offered at the next start of Claude Code or Codex.* or *Still Hole <version>.*

> **OpenIDEA:** a bar at the bottom of the tool window with a × to hide it for this page; it is shown at the first
> start of Claude Code or Codex that finds such a Hole (the page cannot probe at IDE start without a start).

**Session popup.** A popup styled like the favourites popup, titled *Start '<agent spec>' in '<project>'*, centred
like the favourites and location popups: first **+ New Session**, then a separator *Sessions* and the
sessions, newest first. When the start will probably ask (Claude Code or Codex with the consent given, no Debug
Shell, and the last probe found Hole 2.8.0 or newer), it opens **at once**, with *Loading sessions…* (not
selectable) under the separator while the settings are resolved and the sessions are listed; *New Session* can be
chosen meanwhile. Then the popup shows the sessions in place; when there turns out to be nothing to offer (no mount,
an argument conflict, no sessions), the list says *No sessions found* (not selectable) and the popup waits: *New
Session* starts, Esc starts nothing. When the start fails before (e.g. Hole refuses the settings), the popup closes
and the error is reported as without it. Otherwise (e.g. right after the consent question) it opens only when the
sessions are listed, and only when there are some. Each row shows the title (the first
prompt, on one line and cut, when there is none) and, in grey on the right, the git branch, the relative time
(*just now*, *5 min ago*, *3 h ago*, *yesterday*, *4 days ago*, then the date) and *(open in another tab)* for a
session current in another tab of this project; the tooltip shows the first prompt. Speed search filters by the
row text. Choosing a session starts the agent in it, *New Session* starts a new one; **Esc** (the ad text says *Esc
starts nothing*), a click outside or closing the project starts nothing and tells nothing — also while the sessions
are loading. Both entry points (New
Sandbox and favourites) show it.

> **OpenIDEA:** a popup drawn over the tool window, centred instead of at the mouse pointer; the page updates the
> open popup instead of replacing it; no shell environment is read (see [Hole communication](#hole-communication)).
> Instead of speed search a filter field has the focus (it matches the title and the first prompt); ↑ / ↓ and Enter
> choose, as does a click. It opens at once (with *Loading sessions…*) for an agent whose last offer in this tool
> window listed sessions, not after a probe of the IDE start.

- **Claude** sessions are the transcripts `<folder>/projects/<encoded project path>/<id>.jsonl` of this project's
  real path, newest 50; each shows only when it has a prompt that is not a local command (a `/clear`-only session is
  left out). The title is Claude's last `ai-title` / `agent-name`.
- **Codex** sessions are the rollouts `<folder>/sessions/YYYY/MM/DD/rollout-*.jsonl` whose `cwd` is the project, newest
  day first, at most 50 sessions, 30 days back and 2 000 files read; the title is the newest name in
  `session_index.jsonl`, otherwise the first prompt. Compressed rollouts (`.jsonl.zst`) are skipped. The plugin does
  not read Codex's SQLite index.

**The hook.** Every `hole start` of a tracked tab gets a folder of its own, `<plugin directory>/session/<instance
ID>/`, mounted read-write with `--library <folder>:/tmp/hole-idea-session:rw` after the image paste folder; it is
deleted when the process has exited (and swept after a crash, like the paste folders). The agent's `SessionStart` hook
runs `cat >> /tmp/hole-idea-session/events.jsonl; echo >> /tmp/hole-idea-session/events.jsonl` — byte for byte the same
in every start and release — and so reports the session on startup, after `/clear` and after a resume. Claude gets it
with `--settings /tmp/hole-idea-session/claude-settings.json` (a settings layer with only the hook, so the user's own
settings and hooks stay), Codex with `-c hooks.SessionStart=[…]`; Codex asks once in its own *Hooks need review* to
trust it, and the plugin never passes `--dangerously-bypass-hook-trust`. The resume arguments follow:
`--resume <id>` (Claude), `resume <id>` (Codex).

> **OpenIDEA:** the folder lives in the plugin's private directory (*plugin directory*, e.g. on macOS
> `~/Library/Application Support/ai.l0ng.openidea/plugins/.data/lukashornych.hole/files`) instead of `~/.hole`. The
> IDE's file API cannot create or delete folders, so the plugin creates it with `mkdir -p` (optional
> `process:mkdir`) and deletes it with `rm -rf` (optional `process:rm`), only for paths it computed under its own
> directory. Without `process:rm` the folders stay.

**Restart.** A restart (and the relaunch of an exited tab) continues the session the exited process was running: the
last session its hook reported, otherwise the session it was started to resume (Codex reports a resumed session only
with the first prompt). It resumes only when that session's transcript is a conversation of this project; otherwise
it starts a new session. When a run that resumed a session exits non-zero by itself before its hook reported anything,
the next Restart starts a new session — so also when the failure came from Hole (e.g. Docker not running); once the
hook reported, the session ran, and a later crash keeps it. The duplicate-ID retry keeps the
session.

**Tracking is off** for a start when Hole is older than 2.8.0, the consent is not given, no mount brings the agent's
folder, the plugin may not read that folder (`fs.read`), the start is a Debug Shell, or the agent arguments conflict — the user's *Agent arguments* or
`agents.<agent>.args` of the settings, checked as one list. Both agents: a `--`. Claude: `--settings`, `--resume`, `-r`, `--continue`, `-c`, `--session-id`,
`--fork-session`. Codex: `resume`, `fork`, `exec`, `review`, a `-c` / `--config` override of the `hooks` table, and a
positional argument (a prompt) that does not follow an option written without `=`. The sandbox then starts exactly as
before.

> **OpenIDEA:** one more reason: the read permission, also of a mount that would be in effect (a longer container
> path the plugin cannot see turns tracking off rather than offer another folder's sessions). When the hook folder
> cannot be created (no `process:mkdir`), the start still resumes the chosen session, as in the IntelliJ plugin,
> but reports nothing: a Restart continues the session it was started to resume. The consent question is asked also
> when the agent arguments conflict; the conflict then turns that start's tracking off.

### Image paste

An agent in the sandbox cannot read the host clipboard, and the terminal pastes text only. So in a sandbox tab,
**`Cmd+V`** (on other systems `Ctrl+Shift+V`, `Shift+Insert`) and **`Ctrl+V`** on every system, pressed with an
**image on the clipboard**, save the image as PNG into the sandbox's paste folder and type its container path into the
terminal as a bracketed paste (`ESC[200~/tmp/hole-idea-paste/20261027-101503-1.png ESC[201~`, no Enter); Claude Code
turns it into `[Image #1]`. Without bracketed paste mode (e.g. a debug shell) the path is typed plain. With text on
the clipboard both keys behave as before. When the clipboard holds both an image and text (e.g. cells copied from a
spreadsheet on macOS), the image wins, so screenshot tools that also put a file name there work. Only a key press in
the IDE reads the clipboard; nothing inside the sandbox can read it (writing to it is described in
[Copy to the clipboard](#copy-to-the-clipboard)).

> **OpenIDEA:** the page takes the image from the browser's `paste` event of the focused terminal (the IDE gives a
> web view's code no clipboard read); the page sends the PNG to the plugin's code, which writes it into the paste
> folder. So the image comes with the keys the browser pastes with: `Cmd+V` on macOS, `Ctrl+Shift+V` and
> `Shift+Insert` elsewhere (and `Ctrl+V` where the browser takes it for a paste); `Ctrl+V` on macOS goes to the
> program as before. Other formats than PNG are converted to PNG in the page. The 10 MB limit applies to the PNG the
> code receives.

- **Paste folder**: `<plugin directory>/paste/<instance ID>/` (the plugin directory is private, `0700`), mounted
  read-only with `--library <folder>:/tmp/hole-idea-paste` after the user's libraries; the command preview shows it.
  It is created before every `hole start` (also the duplicate-ID retry and a restart, which get a new folder) and
  deleted when the process has exited (with OpenIDEA: when the tab's terminal ends, a moment before Hole finishes its
  teardown). The folder is `0755`, the images are owner-only (the plugin's file API), which a container reads where
  Hole maps the host user (Linux) or the VM shares files as that user (macOS). Folders left behind (page reloaded, IDE killed) are removed when the tool
  window opens: those not of a running instance in `hole list --json` and older than 10 minutes.
- **Off**: when *Image paste* is unticked, the folder path contains `:` or `$` (Hole cannot mount it), it cannot be
  created, or `process:mkdir` is not granted, the sandbox starts without the mount; a paste of an image then tells the
  user why, once per sandbox.
- **Limits**: one clipboard image per paste, at most 10 MB as PNG; failures (too big, not readable, the sandbox
  ended) show a balloon and type nothing. Copied image files and drag and drop are not supported.
- With a global `files.exclude`, Hole warns about entries that match nothing in the paste folder at every start.

> **OpenIDEA:** the folder is in the plugin's private directory instead of `~/.hole/idea-paste`, created and deleted
> like the [session hook folder](#agent-sessions) (`process:mkdir`, `process:rm`); a path with spaces (macOS
> *Application Support*) mounts fine. The sweep runs when the tool window page loads.

### Copy to the clipboard

Programs in the sandbox copy text to the host clipboard through **OSC 52** (`ESC ] 52 ; c ; <base64> BEL`): Claude
Code's `/copy` (in the container it has no native clipboard tool), Codex, neovim, tmux with `set-clipboard on`. The
terminal of a sandbox tab drops the sequence, so the plugin reads it from the output itself, decodes the text and puts
it into the host clipboard. The status bar of the project shows `Hole: copied N characters from <tab title>`; no
balloon, the agent confirms the copy in the terminal itself.

> **OpenIDEA:** the page handles OSC 52 in its terminal (xterm.js) and writes the clipboard through the IDE, which
> needs the optional `clipboard` permission; without it nothing is copied and the status bar says *Hole: copying is
> not permitted*.

- **Never read**: a query (`ESC ] 52 ; c ; ?`) is ignored and gets no answer; the sandbox still cannot read the host
  clipboard.
- **Targets** (`c`, `p`, `s`, `0`–`7`, empty) are not distinguished: every write goes to the system clipboard.
- **Invalid** payloads (not base64, not UTF-8, empty) are ignored. Unlike xterm, an empty payload does not clear the
  clipboard: nothing in the sandbox can wipe it.
- **Limit**: a payload over 1 MiB of base64 (about 768 KiB of text) is dropped whole and the status bar shows
  `Hole: text from <tab title> too large to copy`. Claude Code itself writes no longer sequence.
- **Always on**, no setting: in a regular terminal with OSC 52 support the same sandbox can already write the
  clipboard, so a switch would protect against nothing; every write is visible in the status bar.
- Not guaranteed: OSC 52 wrapped in a DCS passthrough (`ESC P tmux; …`) by a multiplexer the user runs inside the
  sandbox; it is not recognised as such and may or may not be copied.

### File path links

A file path in the sandbox output is a link that opens the file (see [Opening files](#opening-files)), at the line and
column of a `path:line` or `path:line:column` suffix. An absolute path is taken as it is (Hole mounts the project,
libraries and worktrees at their host paths), a relative one against the sandbox's project directory. Only existing
files and directories are linked; files the agent has just created are linked too.

> **OpenIDEA:** the plugin can check only paths inside the IDE project or under its `fs.read` permissions; other
> paths are not linked. A linked file outside the IDE project opens in the system editor, without the line. The terminal
> asks for the links of a line when the mouse is over it (xterm.js), so the scan reads the three lines before it to
> join a wrapped path; a link opens with a click.

Claude Code wraps its output itself, so a long path breaks mid-word into two lines (`…/service/PublishedCampaignSer`,
then `    vice.java`). The terminal sees two separate lines, and neither part is a path on its own. The plugin links
the **continuation** to the joined file when:

- the first part is a path token with a `/` that ends the line at most 8 columns before the right edge of the
  terminal (a full stop or `/` may follow it),
- the continuation is the first token of a following line, with at most 2 other lines in between, and
- the joined path is an existing file.

The first part stays plain text. A path wrapped over more than two lines is joined part by part, and only its last
part is linked.

**Tables** drawn with box characters (`│`, as Claude Code renders Markdown tables) wrap inside their cells. Each cell
is handled like a line of its own: the first part ends at the cell's right border (one character of slack before the
padding), and the continuation is the first token of the cell at the same position (first, second, …) on a following
table line. A horizontal rule (`├───┼───┤`) starts a new table row, so no cell continues across it.

Other layouts (a path split across columns, other programs' own wrapping) are not joined.

> **OpenIDEA:** a line is scanned when the mouse is over it, together with the 12 logical lines before it, so a
> path whose parts span more lines than that is not joined. Columns count screen cells (a wide character takes two).
> The continuation also keeps its own link when it is an existing path and the joined one is not a file.

### Web links

An `http://` or `https://` URL in the sandbox output is a link that opens in the default browser, and so is the target
of an OSC 8 hyperlink a program prints (only an `http(s)` target; other schemes do nothing). A URL ends at whitespace,
a quote, an angle bracket or a table border; a trailing full stop, comma, colon, `!`, `?`, `*` and a closing bracket
the URL does not open are left out. A path inside a URL is never a file link. A URL the program broke over lines
itself is linked up to the break only; URLs over 2,048 characters are not linked. When the IDE cannot open the browser
the link is copied to the clipboard instead, and a notification says so without showing it (a sign-in link may carry
a token).

> **OpenIDEA:** a click on a link in the web view cannot open a browser window itself (`window.open`, xterm.js's
> default for OSC 8); the page asks the plugin code, which calls `host::open_url`.

### Send a selection to the agent

Selected lines of an editor go to the agent of a running sandbox as a reference with a note, without copying them by
hand.

1. Select text in a text editor and open *Show Context Actions* (`⌥↵` / `Alt+Enter`) or click the bulb. The list
   contains **Hole: Send Selection to Sandbox…** whenever the selection is not empty, whether a sandbox runs or not.
2. Choosing it opens the **Send to Agent** dialog (modal, centred) in the IDE window of that editor:
   - **Reference** (read-only): an `@` mention, `@<path>:<first>-<last>`, or `@<path>:<line>` for one line; lines
     are 1-based, a selection that ends at the start of a line leaves that line out. The path is relative to the
     chosen sandbox's project directory when the file is inside it, else absolute.
   - **Sandbox**: the running agent tabs of that window's Hole tool window (mode *agent*, state *running*; Debug
     Shells and starting, stopping or exited tabs do not count), shown as
     `<agent> · <terminal title> · <instance ID> — <folder>` (the title once the agent set one); preselected is the
     tool window's selected tab when it is one of them, else the first. **When none runs**, the dialog says *No
     agent is running in the Hole tool window. Start one to send a note.*, the note cannot be typed and *Send* is
     disabled. The list is the one of the moment the dialog opened.
   - **Note**: a text area with the focus, at most 8,192 characters (UTF-16 code units); it may be empty, then only
     the reference is sent.
   - **Send** (`⌘↵` / `Ctrl+Enter`); `Escape` or closing the dialog cancels.
3. *Send* types into the chosen tab, as one bracketed paste, and presses Enter:
   ```
   <reference>
   <note>
   ```
   Line breaks are sent as LF; control characters other than LF and TAB are removed from the note and the path. The
   dialog closes and the tool window comes to the front with that tab selected.
4. Nothing is typed, and the user is told why, when
   - the tab ended or restarted meanwhile (another instance ID): *The sandbox <id> is no longer running.*
   - the program in the tab has not asked for bracketed paste (the agent is still starting, or the tab is not at an
     agent's input): *The agent in <id> is not ready for input.*

   When the send is not confirmed within 10 s, the dialog stays open and a warning *Note not confirmed* asks to
   check the sandbox before sending again (the note may still arrive). A file path longer than 4,096 bytes is
   refused.

Text already typed in the agent's input goes out together with the note. Claude Code queues a message sent while it
works; Codex takes it as steering. A file outside the project directory is referenced by its host path, which means
something inside the sandbox only when a library mounts it at the same path.

> **OpenIDEA:** the action is a code action without a kind, offered by the plugin for every language; in a read-only
> document the bulb does not show (the IDE's rule), `⌥↵` still lists the action. The `@` mention is written as the
> IDE's own *Send to Agent* writes it. A picked action is resolved without an IDE window, where the plugin cannot open
> a dialog, so the code posts an event to the tool windows, and the Hole tool window of the IDE window whose project
> holds the file (the deepest open project) opens the dialog in its own window; for a file outside every open project
> the window whose Hole tool window was used last takes it (as for *Hole: Start Favourite…*). The code knows no
> sandboxes, and an editor's provider call must answer within 50 ms, so the action is offered for every selection and
> the tool window decides in the dialog. When that Hole tool window has not been opened since the IDE started, no
> page takes the event and picking the action does nothing (no sandbox can run then either). A refusal of step 4
> arrives as a warning notification *Note not sent* after the dialog has closed, so the note is lost; *Note not
> confirmed* means that the plugin's code did not answer in time (a late answer may still deliver the note). The
> dialog has no Cancel button; the IDE draws its Close. The diff viewer offers no plugin actions, so the action is not
> available there.

> **OpenIDEA:** a project opened through a symbolic link gets absolute references: Hole lists the sandbox's project
> directory by its real path, while the IDE gives the file's path through the link, so the file is not recognised as
> inside it.

### Send files to the agent

Files and folders selected in the Project view, or the file of an editor tab, go to the agent the same way.

1. The context menus of the Project view, of an editor tab and of the editor have **Send to Hole…** (with the Hole
   tool window's icon). In the editor it sends the selected lines (the first selection) like *Hole: Send Selection
   to Sandbox…*, or the file without lines when nothing is selected. It is also in Find Action, where it acts on the
   focused editor like the editor's menu, and with nothing to send only says *Select files or folders in the Project
   view, or text in an editor, to send them to a sandbox.*
2. Choosing it opens the **Send to Agent** dialog, as for a selection, with these differences:
   - **Reference** (read-only) for one file or folder, **References** (read-only, up to four lines, then it scrolls)
     for more: one `@` mention per line, `@<path>`, relative to the chosen sandbox's project directory when inside
     it, else absolute. A folder ends with `/`; the project directory itself is `@./`. There are no line numbers.
   - The note's placeholder speaks of *these files*.
3. *Send* types the mentions, one per line, and the note under them, as one bracketed paste followed by Enter;
   everything else (cleaning, refusals) is as for a selection.

At most 100 files and folders whose absolute paths take at most 8 KiB together go at once (about 60 files of a deep
source tree); with more, a warning says *Too many files to send at once: select at most 100 files and folders, with
paths of at most 8 KiB together.* and no dialog opens.

> **OpenIDEA:** the command gets the selection through `Invocation::selected_paths`. The entry sits in the plugins'
> group of the menus, below the IDE's own *Send to Agent* (the IDE decides the place). Reading the editor's lines
> needs the optional `editor.read` permission; without it *Send to Hole…* always sends the file without lines. The
> command runs with the IDE window, so it first brings the Hole tool window of that window to the front; the dialog
> still opens from the tool window page, which alone knows the sandboxes. A tool window that was never opened since
> the IDE started comes up empty, and the dialog does not open (no sandbox can run there yet).

### Opening files

A file inside the IDE project (a project settings file, a linked path) opens in an IDE editor tab. A file outside it
(the global settings file, a project settings file of a worktree or external sandbox, a library path) opens in the
system's default text editor (`open -t` on macOS, `xdg-open` on Linux). When that is not possible (the optional
`process:open` / `process:xdg-open` permission is refused, or the program does not exist on this system), the path is
copied to the clipboard and a balloon says *Copied the path of <file>; open it in your editor.*

> **OpenIDEA:** a new section. The IDE opens only project files in its editors, and `host::open_url` takes only
> `http(s)` URLs, so files outside the project go to the system editor. A permission for a program that does not
> exist (e.g. `process:xdg-open` on macOS) is shown as granted, so the plugin treats a failed run as the fallback case.
> `xdg-open` is tried before `open -t` (on Linux `open` may be another program). Without the `clipboard` permission
> either, a balloon says *<file> is outside the project; the plugin may neither open it in the system editor nor copy
> its path.*

### New Sandbox dialog

The dialog always opens with **default values** (no memory of previous ad-hoc values), so an ad-hoc start is a single
click. Favourites are an explicit choice of the user; they are not listed in this dialog.

Form fields:

- **Agent** – an editable combo suggesting the built-in agents `claude`, `gemini`, `codex`; any other name can be
  typed. Agent and profile are not validated here: Hole reports a wrong combination at start (before a tab opens with
  Hole 2.8.0 or newer).
- **Profile** – none by default, or a profile defined in Hole settings (`agent:profile`).
- **Project path** – an editable combo box. Default `.`, meaning the IDE project root (the process working directory).
  Any absolute path can be typed. The dropdown suggests all git worktrees of the project (`git worktree list --porcelain`)
  and a *Browse…* item.
- **Hole settings** – links to the settings files, see [Hole settings files](#hole-settings-files).
- **Sandbox options** (checkboxes): Docker-in-Docker sidecar (`--with-docker`), unrestricted network (`-u`), trust
  project settings (`--trust-project`), log network access on exit (`-n`), rebuild images (`-r`), update agents before
  start (`--update-agents`), and **Image paste** (on by default; not a Hole flag, see [Image paste](#image-paste)).
  With Hole 2.8.0 or newer the form runs `hole settings resolve` (debounced, with the IDE project root when the path
  is empty or not a directory); when the settings turn the sidecar on (`container.docker`), the Docker-in-Docker
  checkbox shows checked and disabled with the hint *enabled by the settings*. The favourite and the command keep the
  user's own value; the preview adds *(Docker-in-Docker enabled by the settings)*. A failed resolve shows nothing
  here.
- **Libraries** – repeatable rows of host path and `:rw` flag (`--library PATH[:rw]`).
- **Agent arguments** – free text passed after `--`. For a builtin agent the plugin puts its own arguments before
  them (the user's may start with a subcommand such as `exec`), unless the user already passes the same one: `codex`
  gets `--no-alt-screen` (in its default full-screen mode Codex captures the mouse and opens a clicked file link in
  its own side pane instead of the IDE editor). They show in the command preview, not in the field, and a debug
  start leaves them out like the user's.
- **Command preview** – read-only, shows both the *Start* and the *Debug* command exactly as they will be executed,
  updated live. The arguments of [session tracking](#agent-sessions) (the hook folder, `--settings`, `-c hooks…`,
  `--resume`) are not shown: whether a sandbox gets them is decided at start.

> **OpenIDEA:** the dialog is a modal plugin dialog (a web page); *Browse…* uses the IDE's folder chooser. The
> agent, profile and project path are text fields with suggestions. Profile suggestions come only from the settings
> files the plugin may read (inside the IDE project, or the global file with the optional `fs.read:~/.hole`
> permission). A project path or library outside what the plugin may read is not checked here (*Directory does not
> exist.* appears only for paths it can see); Hole reports a missing one at start. `~` and `~/…` are expanded at the
> start with the home directory Hole reports; when the plugin cannot learn it (`HOLE_SETTINGS_FILE` set in the
> environment), such a start is refused with a notification.

Buttons:

- **Save as Favourite…** – first asks (*Save as Favourite*): *Store the project path '<path>' in the favourite? It
  will always start there. Otherwise the location is chosen at every start.* with **Store Path**, **Choose at Start**
  and **Cancel** (asked also for `.`, which is how a project without worktrees skips the location popup). Cancel
  aborts; otherwise *Edit Favourites* opens with a new favourite prefilled from the current form, with the path as
  typed (`~` not expanded) or without one.
- **Cancel**.
- **Start in Debug Shell** – an alternative run, not a checkbox. It uses the same form, adds `-d`, and leaves out the
  agent arguments (Hole does not accept `-d` together with arguments after `--`).
- **Start** – starts the sandbox in a new tab.

> **OpenIDEA:** the three-button question is drawn inside the dialog (the IDE's own confirmation has OK and Cancel
> only). There is no page **Cancel**: the IDE gives every plugin dialog its own Close (a button on macOS, the title
> bar's × elsewhere; Escape everywhere), so a second one would repeat it. The same holds for Edit Favourites, whose
> **OK** saves and whose Close discards the changes.

### Edit Favourites dialog

A master–detail dialog: the list of favourites on the left (grouped *This project* / *All projects*, with add,
remove and copy actions, the agent as the tooltip of a row), the same form as New Sandbox on the right, plus:

- **Name**,
- **Stored in** – *This project* or *All projects*, both in the plugin's storage on this machine.

> **OpenIDEA:** favourites are kept in the plugin's key-value storage: *All projects* under one key, *This project*
> under a key per project root. They are not shared through version control (no `.idea/hole.xml`) and not roamed
> (no Settings Sync); moving or renaming the project folder leaves its *This project* favourites behind.

The **Project path** is **optional** here: empty (shown as *Choose at start*) means the location popup at every start
(see [Starting a favourite](#starting-a-favourite)). Its hint reads *Empty: choose the project root, a git worktree or
an external folder at every start. `.` is the IDE project root.* A non-empty path is validated as in New Sandbox (a
relative path against the current project) and stored as typed (`~` is expanded at start); an empty one is not
validated. The settings links and the command preview use the stored path, or `.` when it is empty. Copying a
favourite copies its path.

> **OpenIDEA:** the *All projects* hint about Settings Sync and the loading of favourites saved by versions before
> 2026-10-28 are left out (no roaming, no older data).

### Hole settings files

Both dialogs (and the sandbox header, see above) show links to the settings files. The plugin does not compute their
paths itself; it asks Hole with
`hole settings get global` and `hole settings get project <resolved path>`, which resolve them exactly like
`hole start` (including the `HOLE_SETTINGS_FILE` / `HOLE_PROJECT_SETTINGS_FILE` overrides of the IDE's environment).
The calls run in the background, debounced, and again whenever the project path changes.

> **OpenIDEA:** "of the user's shell environment" became "of the IDE's environment" (see
> [Hole communication](#hole-communication)).

- The **global** settings file and the **project** settings file of the selected (resolved) project path: when the
  file exists, its path with *Open* and the icon below. When it does not exist, its path is shown dimmed with
  *(not created)* and a **Create** link. When Hole cannot tell (e.g. Hole is not installed, the project path is not a
  directory, a rejected override), the row is hidden.

**Open** opens the file (see [Opening files](#opening-files)); an icon next to it opens the file in the system's
default editor. **Create** asks for confirmation and runs `hole settings create global` / `hole settings create
project <path>` in the background (Hole writes its template with `$schema`); the dialog stays open and re-runs its
checks, so the row switches to *Open* and agent / profile suggestions are refreshed. The plugin never passes
`--overwrite` / `--append`.
The plugin does **not** provide a GUI for the settings content in general, because Hole's settings keys change
often. Only a few common day-to-day settings get a narrow editor of their own — the network entries of the
[Network window](#runtime-network) and the [libraries](#libraries) — each limited to its top-level key; everything
else is edited in the file. The files stay Hole's: unknown keys are kept, and the plugin never validates them beyond
the key it edits.

> **OpenIDEA:** *Open* follows [Opening files](#opening-files); whether OpenIDEA validates the file against its
> `$schema` is not promised.

## How it will work

### GUI

The tool window, the dialogs and the popups are web pages of the plugin, drawn on the IDE's theme variables; the
terminal is [xterm.js](https://xtermjs.org/), bundled with the plugin and built from source.

> **OpenIDEA:** OpenIDEA gives plugin pages no UI components and no terminal widget, so the plugin brings its own.

### Hole communication

Based on the dialog, the plugin builds a `hole start` command line and runs `hole` **directly as the process** of the
tab's terminal (no intermediate shell), with the IDE project root as the working directory and the terminal's
`TERM=xterm-256color`. The process ending is therefore the signal that the sandbox is gone.

> **OpenIDEA:** the terminal is a PTY of the plugin's page (the IDE's web-frame PTY bridge); the IDE sets
> `TERM=xterm-256color` itself, and the plugin must not add it: the IDE refuses a variable its own environment has,
> which `TERM` is when the IDE was launched from a shell. The IDE reports a process that ends by itself, but not one it ends itself (a stop,
> see below, or an idle reclaim of the plugin, see [Known limitations](#known-limitations)); for those the plugin
> relies on `hole list`: an instance that disappears from it while its tab still runs ends the tab as *Exited*.

**Environment.** Hole runs with the environment the IDE gives the programs it starts: the IDE's own plus the
variables of the user's login shell, which the IDE reads at its start and on *File › Reload Environment*. Hole expands
`$VAR` in its settings (`environment`, agent arguments, paths) from its own environment, reads `HOLE_*` switches from
it, and finds `docker`/`podman` on its `PATH`. After changing the shell profile, run *File › Reload Environment*
before starting a sandbox. A running sandbox keeps the environment it was started with.

> **OpenIDEA:** the IDE gives a PTY program only its own environment, without the login shell's variables (a
> program it starts otherwise gets them), so the plugin adds them itself. Before the first start of the tool window
> the page runs `printenv` in a PTY and keeps the variable names (never the values); every start then runs `printenv`
> as an ordinary process and adds the variables the PTY lacks to the environment of `hole start`, except the
> terminal's and the shell's own (`TERM`, `COLORTERM`, `TERM_PROGRAM`, `TERM_PROGRAM_VERSION`, `PWD`, `OLDPWD`,
> `SHLVL`, `_`) and those the IDE refuses because they
> change what a program loads (`LD_*`, `DYLD_*`, `NODE_OPTIONS`, …). The IDE takes at most 64 added variables of at
> most 4 KiB each: `HOLE_*` variables come first, then by name; the rest is left out (only their count is logged).
> This needs the optional `process:printenv` permission. Without it the first start of the tool window notifies
> *Hole sandboxes start without your shell variables* (once per tool window) and points to the permission and to
> *File › Reload Environment*. When a listing fails otherwise (the page's is tried again at the next
> start), the sandbox starts without them, as before. Before a start, the tool window checks the variables with the
> IDE (by starting `printenv` with them) and leaves out each one the IDE refuses, so the others still reach the
> sandbox. When the IDE still refuses the added variables, the start is repeated once without them; once that start
> prints something, a notification says *Hole sandbox started without your shell variables* (once per tool window; when it fails too, only its own error is shown), and later starts of
> the tool window go without them; *File › Reload Environment* also adds
> them, until the IDE restarts. The plugin does not read the shell environment before every start (no
> `$SHELL -l -i -c`, no *Reading shell environment* progress, no *Could not read the environment* dialog): it cannot
> run the user's shell under a pinned permission, and triggering the IDE's reload would need a high-risk permission
> and touch the whole IDE.

**Approving `hole`.** `hole` runs under the plugin's `process:hole` permission. The IDE pins the approved file by its
content, so after `hole update` it asks the user to approve `hole` again before the plugin can run it.

> **OpenIDEA:** a new paragraph (the IDE's permission model).

The plugin generates the 6-character instance ID (`[a-z0-9]`) itself and passes it with `--instance-id`. The header
metadata and the lifecycle status are read by polling `hole list --json --no-gc` (one unfiltered call for all
sandboxes, fanned out by instance ID; every second while starting, less often afterwards). `--no-gc` keeps each poll from running Hole's cleanup of dead sandboxes, which costs several container
engine calls; Hole still cleans up on every `hole start`. These options were added to Hole for the plugin and
released in **Hole 2.6.0** (see the [Hole README](https://github.com/lukashornych/hole#machine-readable-list)).

**Settings resolved before the start (Hole 2.8.0 or newer).** After the probe, every start
and restart (also of a debug shell) runs `hole settings resolve <agent[:profile]> <project directory>` with the
environment of that start, so `HOLE_SETTINGS_FILE` and `$VAR` are the ones `hole start` sees. When Hole refuses the
settings (invalid settings, an unknown profile, an `extends` cycle, an unknown or disabled agent, a bad override
variable), a balloon *Cannot start '<agent spec>' in '<project>': <Hole's message>* appears and **no tab opens**; for
a restart (*Cannot restart …*) the running sandbox is left alone. Hole's message can quote a settings value, so it
is shown only in the balloon and never logged; neither is the printed document. Errors `resolve` does not cover
(project trust, the container runtime, images, hooks) still appear in the tab. The plugin gates on the version only
(`hole version` ≥ 2.8.0; development builds count) and never interprets a failed `resolve` of an older Hole; with an
older Hole nothing is resolved and every path behaves as before.

> **OpenIDEA:** "After the environment read and the probe" became "After the probe".

**Minimum Hole version: 2.6.0.** The plugin reads `hole version` (`hole 2.6.0`, `hole 2.6.0 (go install)`; development
builds count as supported). For an older Hole it shows the notice "This plugin needs Hole 2.6.0 or newer. Run
`hole update`." and disables starting sandboxes. When the version cannot be determined, starting stays possible and
Hole shows its own error in the tab. There is no fallback to parsing terminal output or the `hole list` table.
When `hole` cannot be run at all, the notice is "Hole could not be run: <the IDE's reason>. Install Hole 2.6.0 or
newer and allow the plugin to run it (Settings › Plugins › Hole)." and starting is disabled.

> **OpenIDEA:** the last sentence replaces the IntelliJ notice for a Hole that was not found on `PATH`, in
> `~/.local/bin` or at the configured path: the IDE resolves `hole` for the `process:hole` permission, so a missing
> program and a refused permission look the same to the plugin, and there is no path setting.

**Stopping.** The plugin stops a sandbox by ending its terminal: the IDE sends SIGHUP to the **process group** of
`hole start` and SIGKILL to the group if it is still there 1.5 s later. Following Hole's contract for stopping a
sandbox from another program, Hole handles SIGHUP like SIGINT (marks the instance stopping and stops the agent
container), and its teardown watchdog, which runs in its own session, finishes the teardown when the CLI is killed
before it. The plugin never writes Ctrl-C (`0x03`) to the terminal.

> **OpenIDEA:** the plugin cannot send signals; ending the terminal is the only stop. So there is no SIGINT, no
> waiting for the teardown and no *Force Stop*. The teardown is visible only in `hole list` (the instance shows
> `stopping`, then disappears, within about 2 s, see [platform](platform.md#spike)).

### Sandbox lifecycle

- **Sandbox ends from within** (e.g. `/exit` in the agent): Hole tears down, the `hole` process exits, the tab closes and
  the previously selected tab is selected.
- **Hole fails** (the `hole` process exits with a non-zero code without the plugin having stopped it, e.g. an unknown
  profile or Docker not running): the tab stays open so the error output can be read, the header shows
  *Exited with code N* with a **Close** button; the toolbar's **Restart** starts it again. Stops requested by the
  plugin (tab close, restart, IDE exit) always close the tab or restart it; they report no exit code.
- **Tab is closed by the user**: no confirmation. The plugin ends the terminal (see *Stopping*), the tab closes at once
  and the previously selected tab is selected. Hole's teardown goes on in the background.
- **Restart** (header toolbar, Apply, Network window, Libraries window; only while running; with the staged pill
  changes): the terminal is ended like a close; then `hole start` runs again **in the same tab** with a **new instance
  ID** (the old one is still tearing down), the same mode (agent / debug shell), the possibly changed config and a
  fresh probe of Hole (the executable may have changed after `hole update`). With
  [session tracking](#agent-sessions) the agent continues the session the sandbox was running when it can. The
  terminal is replaced, so the old output is gone. A close request during a pending restart wins and closes the tab.
  When the new process cannot be started, the tab shows *Exited with code N* and a notification tells the user that the
  sandbox has stopped and the new Hole process could not be started.
- **Restart of an exited sandbox** (header toolbar or Apply; no confirmation; with the staged pill changes): there is
  no process to stop, so `hole start` runs again at once **in the same tab** with a new instance ID, the same mode and
  config and a fresh probe of Hole, exactly as above. While the new process is spawned the header shows *Restarting
  for N s*; a second Restart is ignored then (also a second click whose turn comes only after the sandbox runs again —
  it never stops it without the confirmation), and *Close* (closing the tab) wins: the tab closes and a process
  spawned meanwhile is ended. When Hole cannot be used, the user is told and the tab stays exited. When the new process
  cannot be started, the tab stays at *Exited with code N* with the **old** exit code and the restart notification
  tells the user why. A sandbox that exited after a failed restart is restarted the same way.
- **IDE is closed**: the IDE ends every terminal of the plugin (SIGHUP, then SIGKILL, to each process group); the
  plugin does nothing and does not wait for shutdown.
- **The IDE ends the terminals** without a stop request (the plugin is reloaded, updated, disabled or its permissions
  change, the window switches project, the page reloads, the tool window is moved to another side): every sandbox of
  the window stops as after a tab close. When the page reloads, its tabs are gone with it.

> **OpenIDEA:** stops are terminal ends instead of SIGINT (see *Stopping*): no *Force Stop*, no 130 exit code to
> ignore, no shell environment read on restart, the old instance ID is never reused. The last bullet is new (see
> [Known limitations](#known-limitations)).
>
> - **The IDE ends the terminal without telling the plugin** (the last bullet): the tab notices that its instance
>   left `hole list` (once Hole had reported it) and, unless the terminal reports its end within 5 s, ends as
>   *Exited* without a code; a sandbox the IDE ended before Hole reported it stays *starting* until it is closed.
> - **The IDE refuses or ends a terminal** (e.g. its output limit): the tab ends as *Exited*, and a notification
>   says *The Hole process could not be started: <the IDE's reason>* (nothing was printed yet) or *The sandbox's
>   terminal ended: <the IDE's reason>*.
> - **A restart prepares the new start first** (the probe and `hole settings resolve`) and ends the running sandbox
>   only when that succeeded; a running sandbox is asked about in the tool window itself.

## Known limitations

> **OpenIDEA:** a new section. These follow from the platform; the plugin documents them for users and does not work
> around them.

1. **Stop is immediate**: no *Stopping for N s* and no *Force Stop*; the teardown shows only in `hole list`.
2. **All sandboxes of a window end** when the plugin is reloaded, updated or disabled, its permissions change, the
   window switches project, the page reloads, or the Hole tool window is moved to another side. Hiding the tool window
   keeps them.
3. **Every `hole update` asks to approve `hole` again** (the `process:hole` permission is pinned to the file's content).
4. **At most 8 sandboxes per IDE window.**
5. **The shell environment is not re-read per start**: after changing the shell profile, run *File › Reload
   Environment* before starting a sandbox.
6. **A fast burst of output ends the sandbox**: more than 256 Ki characters of terminal output queued in the IDE ends
   the terminal, whatever the page does (e.g. `cat` of a large file in a debug shell). Ordinary output, image builds
   and large listings stay below it.
7. **A large paste can end the sandbox**: more than 64 Ki characters of input the program has not read yet end the
   terminal (e.g. a long paste during an image build); the plugin sends input in small portions, but the IDE does not
   tell it how much the program has read.
8. **Files outside the IDE project** open in the system editor, not in an IDE editor; settings edits made by the
   plugin cannot be undone in the IDE.
9. **Favourites stay on this machine** (not shared through version control, not roamed); moving or renaming a
   project folder leaves its project favourites behind.
10. **Send Selection to Sandbox** is not offered in the diff viewer, and in a read-only document only through
    `⌥↵` / `Alt+Enter` (no bulb). It is listed for every selection, also without a running sandbox; it does nothing
    when the Hole tool window of the file's IDE window has not been opened since the IDE started. For a file outside
    every open project it goes to the window whose Hole tool window was used last, and does nothing when that window
    has been closed since, until another window's Hole tool window is clicked (as for *Hole: Start Favourite…*). A
    note whose tab ended before it arrived is lost; text already typed in the agent's
    input goes out with it. While the plugin code is busy with a long call (a `hole list`, a start being prepared)
    the action may be missing from the list for a moment: the IDE drops a provider answer later than 50 ms. In a
    document with embedded languages, a selection that starts inside an embedded fragment is cut to that fragment by
    the IDE, so the reference may cover fewer lines. **Send to Hole…** sends at most 100 files and folders at once,
    and does nothing but show the tool window when it has not been opened since the IDE started.
