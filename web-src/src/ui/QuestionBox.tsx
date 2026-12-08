/** The box of a question drawn in the tool window. Unlike `Overlay` it handles neither Escape nor the focus. */
import type { ComponentChildren } from "preact";

export function QuestionBox({ children }: { children: ComponentChildren }) {
  return (
    <div class="overlay" role="dialog" aria-modal="true">
      <div class="dialog">{children}</div>
    </div>
  );
}
