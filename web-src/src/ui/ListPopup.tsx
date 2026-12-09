/**
 * A list popup drawn by the page, as IntelliJ's list popups: under the control that opened it, or centred in the
 * tool window. Typing goes to the filter, the arrows move the selection, Enter (Shift+Enter) chooses, Escape, a
 * press outside it or leaving the window closes it. The IDE's own popups cannot be placed by a plugin (they open
 * centred in the IDE window, at the size the manifest gives), so the page draws its own.
 */
import type { ComponentChildren } from "preact";
import { useEffect, useLayoutEffect, useRef, useState } from "preact/hooks";
import { Icon, type IconName } from "./icons";
import { useEscape } from "./Overlay";

/** Where a popup opens: under the control (its viewport rectangle), else centred. */
export interface Anchor {
  left: number;
  bottom: number;
}

export function anchorOf(element: Element | null | undefined): Anchor | undefined {
  const rect = element?.getBoundingClientRect();
  return rect ? { left: rect.left, bottom: rect.bottom } : undefined;
}

export type ListItem =
  | { kind: "section"; key: string; label: string }
  | { kind: "separator"; key: string }
  | {
      kind: "row";
      key: string;
      label: string;
      detail?: string;
      icon?: IconName;
      invalid?: boolean;
      title?: string;
      /** Shown at the end of the row (a remove button). */
      end?: ComponentChildren;
      choose(shift: boolean): void;
    };

/** Places the popup inside the window: under the anchor, moved up or left when it does not fit. */
export function placement(
  anchor: Anchor | undefined,
  size: { width: number; height: number },
  view: { width: number; height: number },
): { left: number; top: number } {
  const margin = 8;
  const clamp = (value: number, max: number) => Math.max(margin, Math.min(value, max));
  if (!anchor) {
    return {
      left: clamp((view.width - size.width) / 2, view.width - size.width - margin),
      top: clamp((view.height - size.height) / 3, view.height - size.height - margin),
    };
  }
  return {
    left: clamp(anchor.left, view.width - size.width - margin),
    top: clamp(anchor.bottom + 2, view.height - size.height - margin),
  };
}

export function ListPopup(props: {
  /** The page's own title; none when the filter's placeholder says it. */
  title?: string;
  placeholder: string;
  query: string;
  onQuery(query: string): void;
  items: ListItem[];
  footer?: ComponentChildren;
  /** Shown instead of rows when there are none. */
  empty?: string;
  anchor?: Anchor;
  width: number;
  /** `blurred`: the window lost the focus, which stays where the user put it. */
  onClose(blurred?: boolean): void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const filter = useRef<HTMLInputElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number }>();
  const rows = props.items.filter((item) => item.kind === "row");
  const [active, setActive] = useState(0);
  const current = Math.min(active, Math.max(0, rows.length - 1));
  const onClose = useRef(props.onClose);
  onClose.current = props.onClose;

  useEscape(props.onClose);

  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    setPosition(
      placement(
        props.anchor,
        { width: element.offsetWidth, height: element.offsetHeight },
        { width: window.innerWidth, height: window.innerHeight },
      ),
    );
  }, [props.anchor, props.items.length, props.title]);

  // focused once placed: an element that is not visible yet takes no focus
  const placed = position !== undefined;
  useEffect(() => {
    if (placed) filter.current?.focus();
  }, [placed]);

  useEffect(() => {
    const press = (e: Event) => {
      const target = e.target as Element | null;
      // the control that opened it toggles it itself
      if (!box.current?.contains(target) && !target?.closest?.("[data-popup-anchor]")) onClose.current();
    };
    const blur = () => onClose.current(true);
    document.addEventListener("pointerdown", press, true);
    window.addEventListener("blur", blur);
    return () => {
      document.removeEventListener("pointerdown", press, true);
      window.removeEventListener("blur", blur);
    };
  }, []);

  useEffect(() => {
    box.current?.querySelector(".k-row.active")?.scrollIntoView?.({ block: "nearest" });
  }, [current]);

  let rowIndex = -1;
  return (
    <div
      ref={box}
      class="k-popup"
      role="dialog"
      aria-label={props.title ?? props.placeholder}
      style={{
        width: `${props.width}px`,
        left: `${position?.left ?? 0}px`,
        top: `${position?.top ?? 0}px`,
        // not `visibility: hidden`, which would refuse the focus
        opacity: position ? 1 : 0,
      }}
      onKeyDown={(e) => {
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          e.preventDefault();
          setActive(Math.max(0, Math.min(rows.length - 1, current + (e.key === "ArrowDown" ? 1 : -1))));
        } else if (e.key === "Enter") {
          e.preventDefault();
          const row = rows[current];
          if (row?.kind === "row") row.choose(e.shiftKey);
        }
      }}
    >
      {props.title && <div class="k-popup-head">{props.title}</div>}
      <div class="k-popup-filter">
        <input
          ref={filter}
          placeholder={props.placeholder}
          aria-label={props.placeholder}
          value={props.query}
          onInput={(e) => {
            props.onQuery(e.currentTarget.value);
            setActive(0);
          }}
        />
      </div>
      <ul class="k-list" role="listbox">
        {rows.length === 0 && props.empty && <li class="k-empty">{props.empty}</li>}
        {props.items.map((item) => {
          if (item.kind === "section") {
            return (
              <li key={item.key} class="k-sect" role="presentation">
                {item.label}
              </li>
            );
          }
          if (item.kind === "separator") return <li key={item.key} class="k-sep" role="separator" />;
          rowIndex += 1;
          const index = rowIndex;
          return (
            <li
              key={item.key}
              role="option"
              aria-selected={index === current}
              class={`k-row${index === current ? " active" : ""}${item.invalid ? " invalid" : ""}`}
              title={item.title}
              onMouseMove={() => index !== current && setActive(index)}
              // Shift must still be held when the button is released
              onClick={(e) => item.choose(e.shiftKey)}
            >
              {item.icon && <Icon name={item.icon} />}
              <span class="k-row-label">{item.label}</span>
              {item.detail && <span class="k-row-detail">{item.detail}</span>}
              {item.end && <span class="k-row-end">{item.end}</span>}
            </li>
          );
        })}
      </ul>
      {props.footer && <div class="k-popup-foot">{props.footer}</div>}
    </div>
  );
}
