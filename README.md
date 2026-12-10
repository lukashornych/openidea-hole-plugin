# Hole plugin for OpenIDEA

![A Claude Code sandbox running in the Hole tool window](documentation/user/assets/sandbox-screen.png)

<table>
  <tr>
    <td width="50%"><img src="documentation/user/assets/welcome-screen.png" alt="The Hole tool window with no sandbox running, listing favourites"></td>
    <td width="50%"><img src="documentation/user/assets/favourites-screen.png" alt="The Edit Favourites dialog"></td>
  </tr>
  <tr>
    <td align="center"><em>Start page with favourites</em></td>
    <td align="center"><em>Sandbox options and favourites</em></td>
  </tr>
</table>

Start, manage and switch between [Hole](https://github.com/lukashornych/hole) sandboxes directly from
[OpenIDEA](https://github.com/l0ng-ai/openidea).

> Using IntelliJ IDEA or another JetBrains IDE? See the
> [Hole plugin for JetBrains IDEs](https://github.com/lukashornych/jetbrains-ide-hole-plugin).

## What is it and why?

[Hole](https://github.com/lukashornych/hole) runs AI agents — Claude Code, Gemini CLI, Codex CLI or your own — in
isolated Docker sandboxes, with network access limited to what you allow and project files mounted with
exclusions. It is a CLI tool: you start a sandbox with `hole start claude .` in a terminal.

This plugin gives Hole a home in the IDE: a *Hole* tool window where each tab is one running sandbox with its own
terminal, a dialog to start sandboxes with their options, favourites, links to Hole's settings files and an editor
for the sandbox's network access.

## Features

- **The *Hole* tool window**: one tab per sandbox, each running `hole start` in its own terminal (xterm.js), with the
  status, the agent's terminal title, Restart, Close and the sandbox information (instance ID). A sandbox that exits
  with an error stays as *Exited with code N* and can be restarted in place.
- **Split panes**: sandboxes side by side — *Split Right* / *Split Down* / *Unsplit* in a tab's context menu, or drag a
  tab to the edge of a pane or between the tabs of another one; panes nest, their dividers can be dragged, and moving
  a tab never touches its sandbox.
- **New Sandbox dialog** (*Hole: New Sandbox…*): agent, profile, project path (the IDE project, a sub-folder, a git
  worktree or any folder), Docker-in-Docker, unrestricted network, trust, rebuild, libraries, agent arguments, image
  paste; a preview of the command, links to Hole's settings files, *Start* and *Start in Debug Shell*.
- **Favourites** for this project or for all projects, started from the empty tool window, from `+` or with *Hole:
  Start Favourite…*; a favourite without a stored path asks where to start (worktrees, recent folders, any folder).
- **A header per sandbox**: the project and its git checkout, network and Docker-in-Docker pills that stage a change
  for the next restart, and the settings files (opened in the IDE inside the project, in the system editor outside).
- **Network dialog** (`hole modify`): the allowed and host-gateway entries with their source, the names the gateway
  blocked, Add for the sandbox only or also saved to the global or project settings, Remove.
- **Libraries dialog**: the libraries of both settings files, of this start and of the profile; Add, Edit, Remove.
- **In the terminal**: text a program copies with OSC 52 lands on the clipboard; file paths (also those Claude Code
  wraps) are links that open the file, and web links open in the browser; an image pasted with `Cmd+V` / `Ctrl+V` is
  saved for the sandbox and its path typed in. `Shift+Enter` inserts a new line in the agent's prompt, `⌘←` / `⌘→`
  go to the start / end of the line, and `⌘F` (or *Find in Terminal* in the tab's context menu) searches the output.
- **Send a selection to the agent**: select lines in an editor, press `⌥↵` / `Alt+Enter` and pick *Hole: Send
  Selection to Sandbox…*; a dialog takes a note, and the reference (`@src/main.rs:12-18`) with the note is typed into
  the running agent and sent. **Send to Hole…** in the context menu of the editor, an editor tab or the Project
  view does the same for the selection, the file, or the selected files and folders.
- **Agent sessions** (Claude Code and Codex, Hole 2.8.0+, opt-in): the project's sessions are offered when a sandbox
  starts, and a Restart continues the session the sandbox was running.

## Requirements

- OpenIDEA 0.1.58 or newer (plugin API 1.21)
- Hole 2.6.0 or newer on your login shell's `PATH` (2.8.0 or newer for session tracking)
- macOS or Linux (Hole needs Unix process groups)

## Installation

**From the marketplace (recommended):** open *Settings › Plugins › Marketplace*, search for *Hole* and click
*Install*. If the plugin is not listed yet, refresh the list with *Rescan Plugins* in the gear menu. Updates then
arrive with OpenIDEA's daily plugin update check.

**From a file:** download the `.oiplugin` file of the latest [release](../../releases) and install it with
*Settings › Plugins › Install Plugin from Package File…*.

Either way, OpenIDEA shows the capabilities the plugin asks for before it installs anything.

## Capabilities

OpenIDEA asks you to grant each capability at installation. Optional ones can be refused or revoked later in
*Settings › Plugins*; the plugin keeps working without them and says what is off.

| Capability | Required | Why |
|---|---|---|
| Run `hole` (`process:hole`) | yes | Runs Hole: `hole start` in the tool window's terminals and `hole list`, `hole settings`, `hole modify` and `hole version` to show and change the sandboxes. Without it the plugin cannot do anything. |
| Read the project (`project.read`) | yes | Reads the project's root folder: a sandbox starts there, and its Hole settings are checked for that folder before the start. |
| Open files (`process:xdg-open` on Linux, `process:open` on macOS) | no | Opens Hole's settings files outside the project, and files named in a sandbox's output, in the system editor. Without it the path is copied to the clipboard. |
| Clipboard (`clipboard`) | no | Copies the instance ID, text a sandbox copies (OSC 52), and the path of a file or the link it cannot open. |
| Storage (`storage`) | yes | Keeps the favourites, the recent external folders a favourite started in, and the answers to the plugin's questions. |
| Read `~/.hole` (`fs.read:~/.hole`) | no | Reads Hole's global settings file for the profile names the New Sandbox dialog suggests and for the Network and Libraries dialogs. |
| Write `~/.hole` (`fs.write:~/.hole`) | no | Saves network entries and libraries you add or remove in the Network and Libraries dialogs to Hole's global settings file. |
| Write the project (`project.write`) | no | Saves network entries and libraries to the project's Hole settings file. |
| Create folders (`process:mkdir`) | no | Creates the plugin's own per-sandbox folders for pasted images and session tracking inside its private directory (the file API cannot create folders). Without it image paste and session tracking are off. |
| Delete folders (`process:rm`) | no | Deletes those folders when a sandbox ends. Without it they stay in the plugin's directory. |
| Read `~/.claude` (`fs.read:~/.claude`) | no | Lists your Claude Code sessions of the project, so a sandbox can start in one and a Restart can continue it (only with session tracking on). Without it Claude Code sessions are not tracked. |
| Read `~/.codex` (`fs.read:~/.codex`) | no | Lists your Codex sessions of the project, so a sandbox can start in one and a Restart can continue it (only with session tracking on). Without it Codex sessions are not tracked. |
| Run `printenv` (`process:printenv`) | no | Lists environment variables, so a sandbox sees the variables of your login shell (e.g. a `$PROJECT_PATH` in Hole's settings) that OpenIDEA does not pass to the tool window's terminals. Without it they are missing in the sandbox until *File › Reload Environment*, and the first start says so. |
| Read the editor (`editor.read`) | no | Reads the lines selected in the editor when you send them to a sandbox with *Send to Hole…*. Without it the whole file is sent. |
| Run `git` (`process:git`) | no | Lists the git worktrees of the project for the tool window's project label and for choosing where a favourite starts. Without it the project folder name is shown and no worktrees are offered. |

## Known limitations

These come from OpenIDEA's plugin platform; the plugin cannot work around them.

- **Stopping a sandbox** ends its terminal at once (the program gets a hangup, then a kill 1.5 s later). Hole
  finishes the teardown in the background; there is no *Stopping…* state in the tab and no *Force Stop*.
- **All sandboxes end** when the plugin is reloaded or updated, its permissions change, the window switches project,
  the tool window's page reloads or the *Hole* tool window is moved to another side. Hiding the tool window keeps
  them running.
- **After every `hole update`** OpenIDEA asks you to approve the `hole` program again (it pins the binary's content).
- **At most 8 sandboxes** run per IDE window.
- **The shell environment is read when OpenIDEA starts.** After changing your shell profile (for example a new API
  key), run *File › Reload Environment* before starting a sandbox.
- **At most 64 variables of your login shell** reach a sandbox (OpenIDEA does not pass them to the tool window's
  terminals, so the plugin adds them, within the IDE's limit of 64 added variables of 4 KiB each). `HOLE_*` variables
  come first, then by name. *File › Reload Environment* passes all of them until OpenIDEA restarts.
- **A very fast burst of output** (more than 256 Ki characters faster than the tool window can take them, such as
  `cat` of a large file in a debug shell) ends the sandbox. Ordinary output, image builds and agents are not
  affected.
- **Pasting more than 64 Ki characters** while the program in the sandbox does not read its input (for example during
  an image build) ends the sandbox.
- **Favourites are stored by the plugin on this machine**, not in the project: they are not shared through version
  control, and moving or renaming a project folder leaves its project favourites behind.
- **Files outside the project** (the global settings file, a path in the output) open in the system editor
  (`open -t` on macOS, `xdg-open` on Linux); without that permission their path is copied to the clipboard.
- **Send Selection to Sandbox** is not offered in the diff viewer, and in a read-only file only through `⌥↵` /
  `Alt+Enter`. It is listed for every selection; the dialog opens in the window of the file's project and sends
  nothing when no agent runs there (it does nothing until that window's *Hole* tool window has been opened once). Text you had typed in the agent's input goes out together with
  the note.
- **Session tracking** reads only `~/.claude` and `~/.codex`: an agent folder elsewhere (another `CLAUDE_CONFIG_DIR`,
  a profile mounting another folder) is not tracked.

## Contributing

Developer documentation is in [`documentation/developer/`](documentation/developer/index.md); start with
[development](documentation/developer/development.md).

## License

[Apache License 2.0](LICENSE). Third-party notices: [NOTICE](NOTICE).
