/**
 * The questions of session tracking drawn over the tool window: the consent question, the session popup and
 * the notice for an older Hole. `PageTrackingUi` is the `TrackingUi` of the chooser; it holds what is shown
 * and re-renders `SessionPrompts` on every change.
 */
import { useEffect, useRef, useState } from "preact/hooks";
import type { Choice, SessionPopup, SessionRow, TrackingUi } from "../session/tracking";
import { Icon } from "./icons";
import { Overlay } from "./Overlay";

export const OLDER_HOLE_NOTICE = "Agent session tracking needs Hole 2.8.0 or newer. Run `hole update`.";
export const NEW_SESSION = "New Session";
export const LOADING = "Loading sessions…";
export const NONE = "No sessions found";
export const CANCEL_HINT = "Esc starts nothing";

interface Popup {
  title: string;
  rows?: SessionRow[];
  answer(choice: Choice): void;
}

interface Consent {
  question: string;
  reason: string;
  answer(answer: "track" | "notNow" | "cancel"): void;
}

export interface OlderHoleActions {
  dismiss(): void;
  recheck(): Promise<string>;
}

export class PageTrackingUi implements TrackingUi {
  popup?: Popup;
  consent?: Consent;
  olderHole = false;
  private readonly listeners = new Set<() => void>();

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  openSessions(title: string, rows?: SessionRow[]): SessionPopup {
    // a start never waits for a question another start replaced
    this.popup?.answer({ kind: "cancel" });
    let resolve!: (choice: Choice) => void;
    const answer = new Promise<Choice>((r) => {
      resolve = r;
    });
    const popup: Popup = {
      title,
      rows,
      answer: (choice) => {
        if (this.popup === popup) this.popup = undefined;
        resolve(choice);
        this.changed();
      },
    };
    this.popup = popup;
    this.changed();
    return {
      answer,
      offer: (offered) => {
        popup.rows = offered;
        this.changed();
      },
      dismiss: () => {
        if (this.popup === popup) this.popup = undefined;
        this.changed();
      },
    };
  }

  askConsent(question: string, reason: string): Promise<"track" | "notNow" | "cancel"> {
    this.consent?.answer("cancel");
    return new Promise((resolve) => {
      const consent: Consent = {
        question,
        reason,
        answer: (answer) => {
          if (this.consent === consent) this.consent = undefined;
          resolve(answer);
          this.changed();
        },
      };
      this.consent = consent;
      this.changed();
    });
  }

  showOlderHole(): void {
    this.olderHole = true;
    this.changed();
  }

  hideOlderHole(): void {
    this.olderHole = false;
    this.changed();
  }

  private changed(): void {
    for (const listener of [...this.listeners]) listener();
  }
}

export function SessionPrompts(props: { ui: PageTrackingUi; olderHole: OlderHoleActions }) {
  const { ui } = props;
  const [, setVersion] = useState(0);
  useEffect(() => ui.subscribe(() => setVersion((n) => n + 1)), [ui]);
  return (
    <>
      {ui.olderHole && <OlderHoleNotice ui={ui} actions={props.olderHole} />}
      {ui.consent && <ConsentQuestion consent={ui.consent} />}
      {ui.popup && <SessionList popup={ui.popup} />}
    </>
  );
}

function ConsentQuestion({ consent }: { consent: Consent }) {
  const track = useRef<HTMLButtonElement>(null);
  useEffect(() => track.current?.focus(), [consent]);
  return (
    <Overlay onEscape={() => consent.answer("cancel")}>
      <p class="dialog-title">{consent.question}</p>
      <p>{consent.reason}</p>
      <div class="buttons">
        <button type="button" onClick={() => consent.answer("notNow")}>
          Not Now
        </button>
        <button type="button" class="primary" ref={track} onClick={() => consent.answer("track")}>
          Track Sessions
        </button>
      </div>
    </Overlay>
  );
}

/** The items of the popup: *New Session*, then the sessions filtered by the typed text. */
export function visibleRows(rows: SessionRow[] | undefined, filter: string): SessionRow[] | undefined {
  const text = filter.trim().toLowerCase();
  return rows && (text ? rows.filter((row) => row.searchText.includes(text)) : rows);
}

function SessionList({ popup }: { popup: Popup }) {
  const [filter, setFilter] = useState("");
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.focus(), [popup]);
  const rows = visibleRows(popup.rows, filter);
  // index 0 is New Session, the sessions follow
  const count = 1 + (rows?.length ?? 0);
  const choose = (index: number) => {
    if (index === 0) popup.answer({ kind: "new" });
    else if (rows?.[index - 1]) popup.answer({ kind: "resume", sessionId: rows[index - 1].id });
  };
  return (
    <Overlay onEscape={() => popup.answer({ kind: "cancel" })} wide variant="session">
      <div
        class="session-popup"
        onKeyDown={(e) => {
          if (e.key === "ArrowDown") {
            e.preventDefault();
            setActive((a) => Math.min(count - 1, a + 1));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setActive((a) => Math.max(0, a - 1));
          } else if (e.key === "Enter") {
            e.preventDefault();
            choose(Math.min(active, count - 1));
          }
        }}
      >
        <p class="dialog-title">{popup.title}</p>
        <input
          ref={input}
          class="filter"
          placeholder="Filter"
          aria-label="Filter sessions"
          value={filter}
          onInput={(e) => {
            setFilter(e.currentTarget.value);
            setActive(0);
          }}
        />
        <ul class="popup-list" role="listbox">
          <li
            role="option"
            aria-selected={active === 0}
            class={active === 0 ? "active" : ""}
            onMouseEnter={() => setActive(0)}
            onClick={() => choose(0)}
          >
            <span class="row-title new-session">
              <Icon name="add" />
              {NEW_SESSION}
            </span>
          </li>
          <li class="separator">Sessions</li>
          {rows === undefined && <li class="hint">{LOADING}</li>}
          {rows?.length === 0 && <li class="hint">{NONE}</li>}
          {rows?.map((row, i) => (
            <li
              key={row.id}
              role="option"
              aria-selected={active === i + 1}
              class={active === i + 1 ? "active" : ""}
              title={row.prompt}
              onMouseEnter={() => setActive(i + 1)}
              onClick={() => choose(i + 1)}
            >
              <span class="row-title">{row.title}</span>
              <span class="row-details">{row.details}</span>
            </li>
          ))}
        </ul>
        <p class="hint">{CANCEL_HINT}</p>
      </div>
    </Overlay>
  );
}

function OlderHoleNotice({ ui, actions }: { ui: PageTrackingUi; actions: OlderHoleActions }) {
  const [answer, setAnswer] = useState<string>();
  return (
    <div class="banner" role="status">
      <span>{answer ?? OLDER_HOLE_NOTICE}</span>
      {!answer && (
        <>
          <button
            type="button"
            class="link"
            onClick={() => {
              actions.dismiss();
              ui.hideOlderHole();
            }}
          >
            Don't show again
          </button>
          <button type="button" class="link" onClick={async () => setAnswer(await actions.recheck())}>
            I have updated
          </button>
        </>
      )}
      <button type="button" class="k-ib" title="Close" aria-label="Close" onClick={() => ui.hideOlderHole()}>
        <Icon name="close" />
      </button>
    </div>
  );
}
