---
title: The pages port OpenIDEA's controls onto the frame's theme variables and draw their own popups
date: 2026-12-09
updated: 2026-12-09 23:50
status: accepted
kind: feature
issues: []
prs: []
areas: [web-src/src/ui, web-src/src/dialogs, web-src/src/App.tsx, web-src/src/main.css, web-src/src/main.tsx, web-src/src/favourites/start.ts, crates/hole-plugin/src/lib.rs, plugin.toml, NOTICE]
supersedes: []
superseded-by: []
relates: [2026-12-08-openidea-plugin-is-a-stateless-component-with-a-page-that-owns-the-sandboxes]
---

# The pages port OpenIDEA's controls onto the frame's theme variables and draw their own popups

The tool window and the dialog pages got one set of controls (`web-src/src/ui/kit.css`) that copies the metrics and
states of OpenIDEA's own (`src/ui`, IntelliJ's new UI "Islands") and colours them only with the `--openidea-*`
variables a plugin frame receives. Icons are OpenIDEA's vendored expui SVGs, drawn in `currentColor`. The favourites
popup and the location popup stopped being IDE popup dialogs (`popup = true`) and are drawn by the tool window page,
under `+` or centred in the tool window. The dialog pages lost their own title, Close and Cancel, and the empty
tool window became a small page: a title, two buttons and the favourites as a list like the popup's.

## Why

The plugin worked but looked foreign in the IDE, which the developer reported with annotated screenshots (OpenIDEA
0.1.58, macOS, a colour theme): text tabs with an accent underline, a cramped header mixing glyph icons (`ⓘ`, `⚙`)
with text buttons and pills without hover, a black frame around the terminal, popups in the middle of the IDE window
with the title twice and empty space below, two Close buttons and two titles in every dialog, and Network's actions
scrolling out of view. OpenIDEA offers plugins no UI toolkit, so every plugin draws its own controls.

### Previous state

Each page styled its controls ad hoc in `main.css` / `dialogs.css`. The two popups were `[[contributes.dialogs]]`
with `popup = true`: the host centres them in the IDE window at the manifest size, shows the manifest title as a
header, and the page cannot move or resize them. Dialog pages drew a bold title and a primary Close; on macOS
OpenIDEA's `Dialog` adds its own Close to any dialog without footer buttons (`MAC_CLOSE_BUTTONS`), which plugin
dialogs never have.

## Options considered

### Styles: port OpenIDEA's CSS onto the frame variables (chosen)

Copy the structure, metrics and states of `Button`, `Input`, `List`, `Tabs`, `Popup`, `Chip` (`src/ui/*.module.css`
at the SDK tag, Apache-2.0) into one kit; colours from `--openidea-*`; the internal ones derived.

- **Pros:** the closest look reachable from a frame; one place for every control; metrics exact.
- **Cons:** OpenIDEA keeps the hover wash, the control edge, the tab and popup colours internal, so they are
  approximated with `color-mix`; no compact mode, no Inter font in the frame; following OpenIDEA's changes is manual.

### Styles: a hand-written kit after `DESIGN.md`, or only fixing the reported spots (declined)

- **Pros:** no attribution; the smallest diff.
- **Rejected because:** the same work as the port but further from the IDE, or the inconsistency stays and every new
  dialog repeats it.

### Styles: ask OpenIDEA to expose the missing tokens first (declined for now)

- **Pros:** exact colours in every theme, colour themes included.
- **Rejected because:** the developer did not want the dependency; the derived values are close in Islands Dark and
  Light. Worth revisiting when OpenIDEA adds variables ("variables are only ever added" to `FRAME_THEME_TOKENS`).

### Popups: drawn by the page (chosen)

`ui/ListPopup.tsx` under the control that opened it, or centred in the tool window, sized to its rows; Escape, a press
outside it and leaving the window close it, then the focus returns to the terminal.

- **Pros:** under `+` as in IntelliJ; no empty space and no repeated title; the same look as the session popup the
  developer liked.
- **Cons:** bounded by the tool window (a short bottom panel scrolls the list); closing on a click outside and on a
  window switch is the page's own code; *Hole: Start Favourite…* has to reach the page (below).

### Popups: keep the host popup dialogs and fix only their content (declined)

- **Pros:** the host's popup chrome and behaviour.
- **Rejected because:** the API cannot place or size them: centred in the IDE window, at the manifest size, with the
  required non-empty manifest title as a header. Revisit if OpenIDEA lets a plugin anchor or size a popup.

## Decision

**Chosen: the ported kit and page-drawn popups.** They fix every reported spot within the released API. The
derived colours are the trade-off; they go when OpenIDEA exposes the tokens. Native `host::pick` was not an option
for the popups: it blocks the plugin, and with it the poll of every sandbox (see the 2026-12-08 record).

## Key technical details

- `web-src/src/ui/kit.css`: the `--k-*` derived tokens (with the Islands values they approximate in comments) and
  the `k-*` primitives; `.buttons` / `.form` / `.toolbar > button` get the button style, `input` / `select` are
  styled globally (never `textarea`: xterm.js uses one). Rules in [guidelines — page styles](../developer/guidelines.md#page-styles).
- `web-src/src/ui/icons.tsx` `Icon`: expui SVGs in `ui/expui/` are kept unmodified (attribution in `NOTICE`); the
  greys become `currentColor` and the light fill of two-tone icons is dropped at import. `restart`, `info` and `web`
  are drawn there: OpenIDEA 0.1.58 has no monochrome version of them.
- `App.tsx` holds the one open popup (`Popup`), rendered in the empty state too. `startFavourite` returns the location
  popup's state instead of opening a dialog. `+` and *More…* carry `data-popup-anchor`, so the press that toggles
  them is not also an outside press.
- *Hole: Start Favourite…* (`lib.rs` `show_favourites`): a view message reaches the page of every IDE window and is
  lost for a page that is not loaded yet, so the command posts `showFavourites` with the token of the tool window used
  last and also leaves `page/favourites-request` (`{ at }`), which a page loading within 10 s takes.
- No dialog page draws Close or Cancel, on every OS: a page cannot tell the host's footer apart, and Escape and the
  title bar close the dialog where the host draws no Close button.
- The `favourites` and `locations` dialogs are gone from `plugin.toml`, `DIALOGS`, `DialogId` and the Vite inputs.
  The API target stays `^1.21` although the reason the 2026-12-08 record gives for it (popup dialogs) no longer
  applies; lowering it was not checked against the other APIs the plugin uses.
- `main.css` paints xterm.js's viewport with `--openidea-bg`: `xterm.css` paints it black, which showed as a frame
  around the rows the canvas does not fill.

## Verification

- vitest (124 tests): `App.test.tsx` (the popup under `+` with the focus in its filter, `+` again, the keyboard with
  Shift+Enter, filtering and Escape, the location popup of a favourite without a path, *Hole: Start Favourite…* and
  *More…*, a press outside), `dialogs.test.tsx` (Network: the toolbar outside the scrolling list, no page Close or
  title, the context line; `startFavourite` returning the popup state), `protocol.test.ts` (the `showFavourites`
  fixture), `ui/icons.test.tsx`. `cargo test`: `start_favourite_asks_the_tool_window_used_last_for_its_popup`,
  `the_show_favourites_event_matches_its_fixture`. `scripts/build.sh` passes `openidea-plugin check`.
- The built pages were rendered in headless Chromium (Linux) with a fake bridge setting the theme variables:
  Islands Dark — Libraries, the information box, the location popup, Network's Add input; the purple colour theme
  sampled from the screenshots — tabs and header, the `+` popup, Network with a scrolled list, Edit Favourites, the
  session popup; Islands Light — New Sandbox, the *More…* popup, the Settings Files menu, Network's Blocked tab, the
  `+` popup (the filter has the focus). Not rendered: the Libraries Add/Edit form, Network's save choices, the
  restart question, the tab context menu, split panes with an unfocused selected tab. Not yet tried in OpenIDEA.

## Consequences & open follow-ups

- To check in OpenIDEA (see the manual checklist in `development.md`): the cursor over clickable pills (the developer
  saw none before, though the CSS set it), a short bottom tool window, the command with the tool window never shown
  since the IDE started and with two IDE windows, and the colour theme's derived colours.
- The derived colours follow `--openidea-accent`, so a colour theme whose accent is loud gets a loud selected tab;
  the exact `--bg-tab-selected` pair would fix it once exposed.
- The `⚠` glyph still marks staged pill changes and duplicate libraries; IntelliJ uses its warning icon there.

## Related work

- [2026-12-08 — stateless component with a page that owns the sandboxes](2026-12-08-openidea-plugin-is-a-stateless-component-with-a-page-that-owns-the-sandboxes.md):
  chose the page as the owner of all UI and the `^1.21` target for popup dialogs, which this record stops using.

## Timeline

- **2026-12-09** — annotated screenshots, analysis and mock-ups; kit, icons, page popups and dialog layout implemented
