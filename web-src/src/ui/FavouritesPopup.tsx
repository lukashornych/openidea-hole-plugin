/**
 * The popup of `+` (and of *Hole: Start Favourite…*): New Sandbox…, the favourites grouped into This project
 * and All projects, Edit Favourites…. Typing filters the favourites; Shift+click (or Shift+Enter) starts a
 * favourite in Debug Shell.
 */
import { useState } from "preact/hooks";
import type { Favourite, Favourites } from "../favourites/model";
import { agentSpec, type StartMode } from "../protocol";
import { type Anchor, type ListItem, ListPopup } from "./ListPopup";

export function FavouritesPopup(props: {
  favourites: Favourites;
  anchor?: Anchor;
  onNewSandbox(): void;
  onEditFavourites(): void;
  /** Starts a favourite; the popup closes or moves on as the caller decides. */
  onFavourite(favourite: Favourite, mode: StartMode): void;
  onClose(blurred?: boolean): void;
}) {
  const [query, setQuery] = useState("");
  const text = query.trim().toLowerCase();
  const matches = (favourite: Favourite) =>
    !text || `${favourite.name} ${agentSpec(favourite.config)}`.toLowerCase().includes(text);
  const groups = (
    [
      ["This project", props.favourites.project],
      ["All projects", props.favourites.global],
    ] as const
  ).map(([title, list]) => [title, list.filter(matches)] as const);
  const any = props.favourites.project.length + props.favourites.global.length > 0;

  const items: ListItem[] = [];
  if (!text) {
    items.push({ kind: "row", key: "new", label: "New Sandbox…", icon: "add", choose: props.onNewSandbox });
  }
  for (const [title, list] of groups) {
    if (!list.length) continue;
    items.push({ kind: "section", key: `s-${title}`, label: title });
    list.forEach((favourite, index) =>
      items.push({
        kind: "row",
        key: `${title}-${index}`,
        label: favourite.name,
        detail: agentSpec(favourite.config),
        choose: (shift) => props.onFavourite(favourite, shift ? "debug" : "agent"),
      }),
    );
  }
  if (!text) {
    if (any) items.push({ kind: "separator", key: "sep" });
    items.push({ kind: "row", key: "edit", label: "Edit Favourites…", icon: "edit", choose: props.onEditFavourites });
  }

  return (
    <ListPopup
      placeholder="New Sandbox or Favourite"
      query={query}
      onQuery={setQuery}
      items={items}
      empty="No favourite matches"
      footer={any ? "Shift+click starts in Debug Shell" : undefined}
      anchor={props.anchor}
      width={340}
      onClose={props.onClose}
    />
  );
}
