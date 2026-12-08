/** The tab icons, from the IntelliJ plugin's SVGs; light and dark colours come from `main.css` (`data-theme`). */
import type { TabState } from "../session/manager";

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
