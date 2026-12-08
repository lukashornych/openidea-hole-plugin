import { useEffect, useRef, useState } from "preact/hooks";

export interface MenuItem {
  label: string;
  enabled: boolean;
  run(): void;
}

/** The context menu of a tab, at the mouse pointer; Escape or a click elsewhere closes it. */
export function TabMenu(props: { x: number; y: number; items: MenuItem[]; onClose(): void; onRun(run: () => void): void }) {
  const box = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState({ x: props.x, y: props.y });
  useEffect(() => {
    // kept inside the tool window, which may be short
    const element = box.current;
    if (element) {
      setAt({
        x: Math.max(0, Math.min(props.x, window.innerWidth - element.offsetWidth)),
        y: Math.max(0, Math.min(props.y, window.innerHeight - element.offsetHeight)),
      });
    }
    const close = (e: Event) => {
      if (e instanceof KeyboardEvent) {
        if (e.key !== "Escape") return;
        // the terminal would send the Escape to the agent
        e.preventDefault();
        e.stopPropagation();
      }
      props.onClose();
    };
    document.addEventListener("keydown", close, true);
    document.addEventListener("mousedown", close);
    window.addEventListener("blur", close);
    return () => {
      document.removeEventListener("keydown", close, true);
      document.removeEventListener("mousedown", close);
      window.removeEventListener("blur", close);
    };
  }, []);
  return (
    <div ref={box} class="menu tab-menu" role="menu" style={{ left: `${at.x}px`, top: `${at.y}px` }}>
      {props.items.map((item) => (
        <button
          key={item.label}
          type="button"
          role="menuitem"
          disabled={!item.enabled}
          // before the document's mousedown closes the menu
          onMouseDown={(e) => {
            e.stopPropagation();
            if (e.button === 0 && item.enabled) props.onRun(item.run);
          }}
        >
          {item.label}
        </button>
      ))}
    </div>
  );
}
