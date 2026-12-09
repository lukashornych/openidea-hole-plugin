/** A tab of a pane's strip. */
import { type TabView, SessionManager as Manager } from "../session/manager";
import { tabTitle, tooltip } from "../session/presentation";
import { BugIcon, Icon, StatusDot } from "./icons";

interface TabButtonProps {
  tab: TabView;
  /** The tab its pane shows. */
  selected: boolean;
  /** The selected tab of the tool window. */
  focused?: boolean;
  onSelect(): void;
  onClose(): void;
  onMenu?(x: number, y: number): void;
  /** Its place in its pane's strip, for the drop target under the pointer. */
  index?: number;
  dragged?: boolean;
  /** A dragged tab would take its place. */
  dropTarget?: boolean;
  /** Pressed with the main button: it may become a drag. */
  onPress?(x: number, y: number): void;
}

export function TabButton(props: TabButtonProps) {
  const { tab } = props;
  return (
    <div
      class={`tab${props.selected ? " selected" : ""}${props.focused ? " focused" : ""}${props.dragged ? " dragged" : ""}${props.dropTarget ? " drop-target" : ""}`}
      role="tab"
      aria-selected={props.selected}
      data-tab-index={props.index}
      onPointerDown={(e) => {
        if (e.button === 0 && !(e.target as Element).closest(".tab-close")) props.onPress?.(e.clientX, e.clientY);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        props.onMenu?.(e.clientX, e.clientY);
      }}
      title={tooltip(tab.instanceId, tab.projectDirectory ?? tab.info?.projectPath ?? tab.config.projectPath)}
      onMouseDown={(e) => {
        if (e.button === 1) {
          e.preventDefault();
          props.onClose();
        }
      }}
      onClick={props.onSelect}
    >
      <StatusDot state={tab.state} />
      {tab.mode === "debug" && <BugIcon />}
      <span class="tab-title">{tabTitle(tab.config, tab.agentTitle, Manager.folderOf(tab))}</span>
      <button
        type="button"
        class="tab-close k-ib small"
        title="Close"
        aria-label="Close"
        onClick={(e) => {
          e.stopPropagation();
          props.onClose();
        }}
      >
        <Icon name="close" />
      </button>
    </div>
  );
}
