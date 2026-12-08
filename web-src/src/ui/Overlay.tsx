/**
 * A question or an input drawn over a page. Escape closes it and not the dialog behind it: the IDE closes a
 * dialog on every Escape its page leaves alone. Escape is caught on the document, so it works wherever the
 * focus is, and the overlay takes the focus when it opens (the IDE's web view may ignore `autofocus`).
 */
import type { ComponentChildren } from "preact";
import { useEffect, useRef } from "preact/hooks";

/** The overlays open now, innermost last: Escape closes only the innermost. */
const open: object[] = [];

export function Overlay(props: { onEscape(): void; wide?: boolean; form?: boolean; children: ComponentChildren }) {
  const box = useRef<HTMLDivElement>(null);
  const onEscape = useRef(props.onEscape);
  onEscape.current = props.onEscape;

  useEffect(() => {
    const token = {};
    open.push(token);
    const keydown = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || open.at(-1) !== token) return;
      e.preventDefault();
      e.stopPropagation();
      onEscape.current();
    };
    document.addEventListener("keydown", keydown, true);
    const element = box.current;
    if (element && !element.contains(document.activeElement)) {
      const first =
        element.querySelector<HTMLElement>("[autofocus]") ??
        element.querySelector<HTMLElement>("input, button:not([disabled]), [tabindex]");
      first?.focus();
    }
    return () => {
      document.removeEventListener("keydown", keydown, true);
      open.splice(open.indexOf(token), 1);
    };
  }, []);

  return (
    <div class="overlay" role="dialog" aria-modal="true">
      <div ref={box} class={`dialog${props.wide ? " wide" : ""}${props.form ? " form" : ""}`}>
        {props.children}
      </div>
    </div>
  );
}
