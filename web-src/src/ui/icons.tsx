/** The tab icons, from the IntelliJ plugin's SVGs; light and dark colours come from `main.css` (`data-theme`). */
import type { TabState } from "../session/manager";
import add from "./expui/general/add.svg?raw";
import close from "./expui/general/close.svg?raw";
import copy from "./expui/general/copy.svg?raw";
import down from "./expui/general/down.svg?raw";
import edit from "./expui/general/edit.svg?raw";
import refresh from "./expui/general/refresh.svg?raw";
import remove from "./expui/general/remove.svg?raw";
import settings from "./expui/general/settings.svg?raw";
import up from "./expui/general/up.svg?raw";
import exactWords from "./expui/inline/exactWords.svg?raw";
import matchCase from "./expui/inline/matchCase.svg?raw";
import regex from "./expui/inline/regex.svg?raw";
import folder from "./expui/nodes/folder.svg?raw";
import library from "./expui/nodes/library.svg?raw";

/**
 * The toolbar icons: IntelliJ new UI ("expui") icons as OpenIDEA vendors them (Apache-2.0, see NOTICE), and three
 * drawn in their style where OpenIDEA has no monochrome one. The greys become `currentColor`, so an icon follows
 * its button's colour; the light fill of the two-tone ones is dropped (it would be a light patch in dark themes).
 */
const EXPUI = { add, close, copy, edit, refresh, remove, settings, folder, library, up, down, matchCase, exactWords, regex };

const DRAWN = {
  restart:
    '<svg width="16" height="16" viewBox="0 0 16 16" fill="none"><path d="M13.5 8A5.5 5.5 0 1 1 11.9 4.1" stroke="#6C707E" stroke-linecap="round"/><path d="M12.5 1.5V4.5H9.5" stroke="#6C707E" stroke-linecap="round" stroke-linejoin="round"/></svg>',
  info: '<svg width="16" height="16" viewBox="0 0 16 16" fill="none"><circle cx="8" cy="8" r="6.5" stroke="#6C707E"/><path d="M8 7v4.5" stroke="#6C707E" stroke-linecap="round"/><circle cx="8" cy="4.75" r="0.75" fill="#6C707E"/></svg>',
  web: '<svg width="16" height="16" viewBox="0 0 16 16" fill="none"><circle cx="8" cy="8" r="6.5" stroke="#6C707E"/><path d="M1.5 8h13M8 1.5c-3.3 3.4-3.3 9.6 0 13M8 1.5c3.3 3.4 3.3 9.6 0 13" stroke="#6C707E"/></svg>',
};

export type IconName = keyof typeof EXPUI | keyof typeof DRAWN;

const MARKUP: Record<string, string> = Object.fromEntries(
  Object.entries({ ...EXPUI, ...DRAWN }).map(([name, svg]) => [
    name,
    svg
      .replace(/<!--[\s\S]*?-->/g, "")
      .replace(/#(?:6C707E|CED0D6)/gi, "currentColor")
      .replace(/fill="#EBECF0"/gi, 'fill="none"')
      .replace("<svg ", '<svg class="icon" aria-hidden="true" ')
      .trim(),
  ]),
);

/** A 16 px toolbar icon in the colour of the text around it; the button carrying it names it (`aria-label`). */
export function Icon({ name }: { name: IconName }) {
  return <span class="icon-box" dangerouslySetInnerHTML={{ __html: MARKUP[name] }} />;
}

const LABEL: Record<TabState, string> = {
  starting: "Starting",
  running: "Running",
  stopping: "Stopping",
  exited: "Exited",
};

export function StatusDot({ state }: { state: TabState }) {
  return (
    <svg class={`status-dot ${state}`} width="16" height="16" viewBox="0 0 16 16" role="img" aria-label={LABEL[state]}>
      <circle cx="8" cy="8" r="4" />
    </svg>
  );
}

export function BugIcon() {
  return (
    <svg
      class="bug"
      width="16"
      height="16"
      viewBox="0 0 16 16"
      fill="none"
      stroke-width="1.2"
      stroke-linecap="round"
      role="img"
      aria-label="Debug Shell"
    >
      <ellipse cx="8" cy="9.5" rx="3.2" ry="4" />
      <path d="M8 5.5v8" />
      <path d="M6 5.6a2 2 0 0 1 4 0" />
      <path d="M4.8 8H2.5M13.5 8h-2.3M4.9 11.2l-2 1.3M11.1 11.2l2 1.3M5.2 6.3 3.5 4.8M10.8 6.3l1.7-1.5" />
    </svg>
  );
}
