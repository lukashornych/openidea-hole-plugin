/** Find in Terminal: searches the scrollback of one tab's terminal, at the top right of it. */
import type { RefObject } from "preact";
import { useEffect, useState } from "preact/hooks";
import { MAC } from "../terminal/keys";
import type { SearchOptions, SearchResult } from "../terminal/xtermTerminals";
import { Icon, type IconName } from "./icons";

/** What the find bar asks of the terminals (`XtermTerminals`). */
export interface FindView {
  find(tabId: string, query: string, options: SearchOptions, direction: "next" | "previous"): void;
  clearSearch(tabId: string): void;
  onSearchResults(tabId: string, listener: (result: SearchResult) => void): () => void;
  onScreenChange(tabId: string, listener: (alternate: boolean) => void): () => void;
}

export const NO_OPTIONS: SearchOptions = { caseSensitive: false, wholeWord: false, regex: false };

const keys = (mac: string, other: string) => (MAC ? mac : other);

/** `3/12`, `12+` while no match is the current one, `0 results`; nothing without a query. */
export function matchCounter(result: SearchResult | undefined, query: string): string {
  if (!query || !result) return "";
  if (result.count === 0) return "0 results";
  return result.index >= 0 ? `${result.index + 1}/${result.count}` : `${result.count}+`;
}

const TOGGLES: { option: keyof SearchOptions; code: string; label: string; icon: IconName }[] = [
  { option: "caseSensitive", code: "KeyC", label: "Match Case", icon: "matchCase" },
  { option: "wholeWord", code: "KeyW", label: "Words", icon: "exactWords" },
  { option: "regex", code: "KeyX", label: "Regex", icon: "regex" },
];

export function FindBar(props: {
  tabId: string;
  view: FindView;
  query: string;
  options: SearchOptions;
  field: RefObject<HTMLInputElement | null>;
  onQuery(query: string): void;
  onOptions(options: SearchOptions): void;
  onClose(): void;
}) {
  const { tabId, view, query, options } = props;
  const [result, setResult] = useState<SearchResult>();
  const [alternate, setAlternate] = useState(false);

  useEffect(() => view.onScreenChange(tabId, setAlternate), [tabId, view]);

  // every change searches again from the top of the scrollback, as OpenIDEA's terminal does; the highlights go with
  // the bar
  useEffect(() => {
    const off = view.onSearchResults(tabId, setResult);
    if (query) view.find(tabId, query, options, "next");
    else view.clearSearch(tabId);
    return () => {
      off();
      view.clearSearch(tabId);
    };
  }, [tabId, view, query, options]);

  const find = (direction: "next" | "previous") => view.find(tabId, query, options, direction);
  const toggle = (option: keyof SearchOptions) => props.onOptions({ ...options, [option]: !options[option] });
  // every key handled here is kept from the frame bridge, which hands an unhandled ⌘ / Alt / F-key to the IDE
  const onKeyDown = (e: KeyboardEvent) => {
    const primary = MAC ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      props.onClose();
    } else if (e.key === "Enter" && !primary && !e.altKey) {
      if ((e.target as Element).closest("button")) return;
      e.preventDefault();
      find(e.shiftKey ? "previous" : "next");
    } else if (e.key === "F3" || (primary && !e.altKey && e.key.toLowerCase() === "g")) {
      e.preventDefault();
      find(e.shiftKey ? "previous" : "next");
    } else if (primary && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      props.field.current?.select();
    } else if (e.altKey && !e.metaKey && !e.ctrlKey) {
      // by the physical key: ⌥C types `ç` on macOS
      const toggled = TOGGLES.find((t) => t.code === e.code);
      if (toggled) {
        e.preventDefault();
        toggle(toggled.option);
      }
    }
  };
  const counter = matchCounter(result, query);
  const none = !!query && result?.count === 0;
  const canStep = !!query && !!result?.count;

  return (
    <div class="find-bar" role="search" aria-label="Find in Terminal" onKeyDown={onKeyDown}>
      <input
        ref={props.field}
        type="text"
        class={none ? "invalid" : undefined}
        value={query}
        placeholder="Find in terminal"
        aria-label="Find in terminal"
        spellcheck={false}
        onInput={(e) => props.onQuery(e.currentTarget.value)}
      />
      {TOGGLES.map((t) => {
        const title = `${t.label} (${keys(`⌥${t.code.slice(3)}`, `Alt+${t.code.slice(3)}`)})`;
        return (
          <button
            key={t.option}
            type="button"
            class="k-ib"
            title={title}
            aria-label={t.label}
            aria-pressed={options[t.option]}
            onClick={() => toggle(t.option)}
          >
            <Icon name={t.icon} />
          </button>
        );
      })}
      <span class={`find-count${none ? " none" : ""}`} aria-live="polite">
        {counter}
      </span>
      <button
        type="button"
        class="k-ib"
        title={`Previous Occurrence (${keys("⇧↵", "Shift+Enter")})`}
        aria-label="Previous Occurrence"
        disabled={!canStep}
        onClick={() => find("previous")}
      >
        <Icon name="up" />
      </button>
      <button
        type="button"
        class="k-ib"
        title={`Next Occurrence (${keys("↵", "Enter")})`}
        aria-label="Next Occurrence"
        disabled={!canStep}
        onClick={() => find("next")}
      >
        <Icon name="down" />
      </button>
      <button type="button" class="k-ib" title="Close (Escape)" aria-label="Close" onClick={props.onClose}>
        <Icon name="close" />
      </button>
      {alternate && (
        // a full-screen program (Claude Code) keeps what was scrolled away itself; the terminal has only the screen
        <p class="find-note">Only the visible screen: the program keeps its history itself</p>
      )}
    </div>
  );
}
