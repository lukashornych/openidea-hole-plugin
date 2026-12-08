/** The tool window without tabs: New Sandbox, the favourites, why Hole cannot start. */
import type { AppProps } from "../App";
import { type EmptyStateLine, emptyState } from "../favourites/model";
import type { HoleCapability } from "../protocol";

/** Why Hole cannot start, undefined when it can or was not probed yet. */
function cannotStart(capability?: HoleCapability): string | undefined {
  return capability && (capability.status === "unsupported" || capability.status === "notFound")
    ? capability.message
    : undefined;
}

export function EmptyState(props: AppProps & { starting: boolean }) {
  const reason = cannotStart(props.capability);
  const line = (l: EmptyStateLine, index: number) => {
    switch (l.kind) {
      case "title":
        return <p key={index}>{l.text}</p>;
      case "newSandbox":
        return (
          <p key={index}>
            <button type="button" class="link" disabled={props.starting} onClick={props.onNewSandbox}>
              {l.text}
            </button>
          </p>
        );
      case "hint":
        return (
          <p key={index} class="hint">
            {l.text}
          </p>
        );
      case "gap":
        return <p key={index}>&nbsp;</p>;
      case "header":
        return (
          <p key={index} class="hint">
            {l.text}
          </p>
        );
      case "favourite":
        return (
          <p key={index} class="favourite">
            <button
              type="button"
              class="link"
              disabled={props.starting}
              // Shift must still be held when the button is released
              onClick={(e) => props.onFavourite(l.favourite, e.shiftKey ? "debug" : "agent")}
            >
              {l.text}
            </button>{" "}
            <span class="hint">{l.secondary}</span>
          </p>
        );
      case "disabledFavourite":
        return (
          <p key={index} class="hint">
            {l.text} {l.secondary}
          </p>
        );
      case "capability":
        return (
          <p key={index} class="notice">
            {l.text}
          </p>
        );
      case "moreAndEdit":
        return (
          <p key={index}>
            <button type="button" class="link" onClick={props.onFavourites}>
              More…
            </button>{" "}
            <button type="button" class="link" onClick={props.onEditFavourites}>
              {l.text}
            </button>
          </p>
        );
      case "editFavourites":
        return (
          <p key={index}>
            <button type="button" class="link" onClick={props.onEditFavourites}>
              {l.text}
            </button>
          </p>
        );
    }
  };
  return <div class="empty">{emptyState(props.favourites, reason).map(line)}</div>;
}
