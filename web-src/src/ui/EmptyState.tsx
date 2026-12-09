/** The tool window without tabs: New Sandbox, the favourites, why Hole cannot start. */
import type { AppProps } from "../App";
import { type EmptyStateLine, type Favourite, emptyState } from "../favourites/model";
import type { HoleCapability, StartMode } from "../protocol";

/** Why Hole cannot start, undefined when it can or was not probed yet. */
function cannotStart(capability?: HoleCapability): string | undefined {
  return capability && (capability.status === "unsupported" || capability.status === "notFound")
    ? capability.message
    : undefined;
}

export function EmptyState(
  props: Omit<AppProps, "onFavourite"> & {
    starting: boolean;
    onFavourite(favourite: Favourite, mode: StartMode): void;
    /** More…: the favourites popup under the row. */
    onMore(link: Element): void;
  },
) {
  const lines = emptyState(props.favourites, cannotStart(props.capability));
  const text = (kind: EmptyStateLine["kind"]) => lines.find((l) => l.kind === kind)?.text;
  const listed = lines.filter((l) => l.kind === "header" || l.kind === "favourite" || l.kind === "disabledFavourite");
  const more = lines.some((l) => l.kind === "moreAndEdit");
  const row = (l: EmptyStateLine, index: number) => {
    switch (l.kind) {
      case "header":
        return (
          <li key={index} class="k-sect">
            {l.text}
          </li>
        );
      case "favourite":
        return (
          <li key={index}>
            <button
              type="button"
              class="k-row"
              disabled={props.starting}
              // Shift must still be held when the button is released
              onClick={(e) => props.onFavourite(l.favourite, e.shiftKey ? "debug" : "agent")}
            >
              <span class="k-row-label">{l.text}</span>
              <span class="k-row-detail">{l.secondary}</span>
            </button>
          </li>
        );
      case "disabledFavourite":
        return (
          <li key={index} class="k-row disabled">
            <span class="k-row-label">{l.text}</span>
            <span class="k-row-detail">{l.secondary}</span>
          </li>
        );
      default:
        return null;
    }
  };
  return (
    <div class="empty">
      <h1 class="empty-title">Hole</h1>
      <p class="hint">{text("title")}</p>
      <div class="empty-actions">
        <button type="button" class="k-btn primary" disabled={props.starting} onClick={props.onNewSandbox}>
          {text("newSandbox")}
        </button>
        <button type="button" class="k-btn" onClick={props.onEditFavourites}>
          {text("editFavourites") ?? text("moreAndEdit")}
        </button>
      </div>
      {listed.length > 0 && (
        <div class="empty-favourites">
          <ul class="k-list">
            {listed.map(row)}
            {more && (
              <li>
                <button type="button" class="k-row" data-popup-anchor="" onClick={(e) => props.onMore(e.currentTarget)}>
                  <span class="k-row-label">More…</span>
                </button>
              </li>
            )}
          </ul>
          {text("hint") && <div class="k-popup-foot">{text("hint")}</div>}
        </div>
      )}
      {text("capability") && <p class="notice">{text("capability")}</p>}
    </div>
  );
}
