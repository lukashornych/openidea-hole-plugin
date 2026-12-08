/**
 * A question or an input drawn over a page. Escape closes it and not the dialog behind it: the IDE closes a
 * dialog on every Escape its page leaves alone.
 */
import type { ComponentChildren } from "preact";

export function Overlay(props: { onEscape(): void; wide?: boolean; form?: boolean; children: ComponentChildren }) {
  return (
    <div
      class="overlay"
      role="dialog"
      aria-modal="true"
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          props.onEscape();
        }
      }}
    >
      <div class={`dialog${props.wide ? " wide" : ""}${props.form ? " form" : ""}`}>{props.children}</div>
    </div>
  );
}
