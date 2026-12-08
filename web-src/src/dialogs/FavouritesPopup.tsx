/**
 * The popup of `+` (and of *Hole: Start Favourite…*): New Sandbox…, the favourites grouped into This project
 * and All projects, Edit Favourites…. Shift+click (or Shift+Enter) starts a favourite in Debug Shell.
 */
import { useEffect, useState } from "preact/hooks";
import type { Favourite, Favourites } from "../favourites/model";
import { startFavourite } from "../favourites/start";
import { agentSpec } from "../protocol";
import type { DialogProps } from "./page";

export function FavouritesPopup({ client, close }: DialogProps) {
  const [favourites, setFavourites] = useState<Favourites>();
  const [origin, setOrigin] = useState<string>();
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    void client.favourites().then(setFavourites, () => setFavourites({ project: [], global: [] }));
    void client.dialogState("favourites").then((state) => client.origin(state)).then(setOrigin, () => {});
  }, [client]);

  const once = async (work: () => Promise<boolean>) => {
    // one start per click: the popup closes only after the round trip
    if (busy) return;
    setBusy(true);
    const done = await work().catch(() => false);
    setBusy(false);
    if (done) close();
  };
  // the location popup, when it opens, replaces this one
  const start = (favourite: Favourite, shift: boolean) =>
    once(() => startFavourite(client, favourite, shift ? "debug" : "agent", origin));
  const open = (dialog: "new-sandbox" | "edit-favourites") => once(() => client.openDialog(dialog, { origin }));

  const groups = favourites
    ? ([
        ["This project", favourites.project],
        ["All projects", favourites.global],
      ] as const)
    : [];
  const any = groups.some(([, list]) => list.length > 0);
  return (
    <div class="popup">
      <button type="button" class="list-row" autoFocus onClick={() => void open("new-sandbox")}>
        New Sandbox…
      </button>
      {groups.map(([title, list]) =>
        list.length ? (
          <div key={title}>
            <p class="group">{title}</p>
            {list.map((favourite, index) => (
              <button
                key={`${title}-${index}`}
                type="button"
                class="list-row"
                onClick={(e) => void start(favourite, e.shiftKey)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void start(favourite, e.shiftKey);
                  }
                }}
              >
                {favourite.name} <span class="dim">{agentSpec(favourite.config)}</span>
              </button>
            ))}
          </div>
        ) : null,
      )}
      {any && <hr />}
      <button type="button" class="list-row" onClick={() => void open("edit-favourites")}>
        Edit Favourites…
      </button>
      {any && <p class="hint">Shift+click starts in Debug Shell</p>}
    </div>
  );
}
