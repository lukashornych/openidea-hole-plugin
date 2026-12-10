/** The Hole tool window: the tab strip, the selected tab's header and terminal, or the empty state. */
import { Fragment, type JSX } from "preact";
import { useEffect, useMemo, useReducer, useRef, useState } from "preact/hooks";
import type { Favourite, Favourites } from "./favourites/model";
import type { LocationState } from "./favourites/start";
import type { HoleCapability, Scope, SettingsFile, StartMode } from "./protocol";
import { type SessionManager, type TabView, SessionManager as Manager } from "./session/manager";
import { type Node, Panes, paneOf } from "./session/panes";
import { restartQuestion } from "./session/presentation";
import { changes } from "./session/staged";
import type { SearchOptions } from "./terminal/xtermTerminals";
import { EmptyState } from "./ui/EmptyState";
import { FavouritesPopup } from "./ui/FavouritesPopup";
import { FindBar, type FindView, NO_OPTIONS } from "./ui/FindBar";
import { Header } from "./ui/Header";
import { Icon } from "./ui/icons";
import { Information } from "./ui/Information";
import { type Anchor, anchorOf } from "./ui/ListPopup";
import { type LocationServices, LocationsPopup } from "./ui/LocationsPopup";
import { DRAG_THRESHOLD, type DropTarget, dropTargetAt } from "./ui/paneDrag";
import { QuestionBox } from "./ui/QuestionBox";
import { TabButton } from "./ui/TabButton";
import { TabMenu } from "./ui/TabMenu";

/** What the page shows a terminal with (`XtermTerminals`). */
export interface TerminalView extends FindView {
  attach(tabId: string, element: HTMLElement): void;
  focus(tabId: string): void;
  /** The text selected in the tab's terminal. */
  selection(tabId: string): string;
}

/** What the tool window asks of the code besides the sandboxes. */
export interface AppServices {
  /** Where a settings file is; undefined when Hole cannot tell (the code has told the user). */
  settingsFile(scope: Scope, projectDirectory: string): Promise<SettingsFile | undefined>;
  createSettingsFile(scope: Scope, projectDirectory: string): Promise<SettingsFile | undefined>;
  openFile(path: string): Promise<void>;
  /** Copies text to the clipboard; false when the plugin may not. */
  copy(text: string): Promise<boolean>;
}

export interface AppProps {
  manager: SessionManager;
  terminals: TerminalView;
  services: AppServices;
  /** The last Hole probe; undefined before it answered. */
  capability?: HoleCapability;
  favourites: Favourites;
  /** Opens the New Sandbox dialog. */
  onNewSandbox(): void;
  onEditFavourites(): void;
  /**
   * Starts a favourite: true when asked for, false when the request failed, or the state of the location popup
   * when the user has to choose where (see `startFavourite`).
   */
  onFavourite(favourite: Favourite, mode: StartMode): Promise<boolean | LocationState>;
  /** What the location popup asks of the code. */
  locations: LocationServices;
  /** *Hole: Start Favourite…*: a new object opens the favourites popup, centred. */
  favouritesRequest?: object;
  /** ⌘F in a terminal: a new object opens the find bar of its tab. */
  findRequest?: { tabId: string };
  /** Opens the Network / Libraries dialog of a tab. */
  onNetwork?(tab: TabView): void;
  onLibraries?(tab: TabView): void;
  /** A closed Network or Libraries dialog changed the settings: offer to restart this instance once. */
  restartOffer?: { instanceId: string };
  onRestartOfferShown?(): void;
}

/** The list popup the page shows: the favourites (`+`, More…) or the location popup of a favourite. */
type Popup =
  | { kind: "favourites"; anchor?: Anchor; pane?: string }
  | { kind: "locations"; state: LocationState; anchor?: Anchor };

/** A question drawn in the page (a blocking IDE prompt would hold up the poll of every sandbox). */
interface Question {
  tabId: string;
  /** Withdrawn when the tab no longer runs (a restart question). */
  whileRunning?: boolean;
  text: string;
  confirm: string;
  onYes(): void;
}

/**
 * The find bar: open for `tabId`, none when undefined. The query and the options stay for the next one; `seq` counts
 * the requests to open it, each of which focuses its field.
 */
interface Find {
  tabId?: string;
  seq: number;
  query: string;
  options: SearchOptions;
}

/** Re-renders on every change of the manager, and every second while a restart is prepared. */
function useManager(manager: SessionManager): TabView[] {
  const [, bump] = useReducer((n: number, _: void) => n + 1, 0);
  useEffect(() => manager.subscribe(() => bump()), [manager]);
  const tabs = manager.views();
  const restarting = tabs.some((tab) => tab.restartingSince !== undefined);
  useEffect(() => {
    if (!restarting) return;
    const timer = setInterval(() => bump(), 1_000);
    return () => clearInterval(timer);
  }, [restarting]);
  return tabs;
}

export function App(props: AppProps) {
  const { manager, terminals, services } = props;
  const tabs = useManager(manager);
  const selected = manager.selected();
  const [question, setQuestion] = useState<Question>();
  const [information, setInformation] = useState<string>();
  const starting = manager.isStarting();
  const panes = useMemo(() => new Panes(), [manager]);
  panes.sync(
    tabs.map((tab) => tab.id),
    selected,
    starting,
  );
  const [layout, relayout] = useReducer((n: number, _: void) => n + 1, 0);
  const [menu, setMenu] = useState<{ tabId: string; x: number; y: number }>();
  const [dragged, setDragging] = useState<string>();
  // a tab that ended while it was dragged is no longer dragged (its node, and with it `dragend`, is gone)
  const dragging = dragged && tabs.some((tab) => tab.id === dragged) ? dragged : undefined;
  const [dropTarget, setDropTarget] = useState<DropTarget>();
  const [popup, setPopup] = useState<Popup>();
  const [find, setFind] = useState<Find>({ seq: 0, query: "", options: NO_OPTIONS });
  const findField = useRef<HTMLInputElement>(null);
  const focusedFind = useRef(0);
  const focusedTab = useRef<string | undefined>(undefined);
  /** One start at a time: a popup closes only after the round trip. */
  const busy = useRef(false);

  useEffect(() => {
    if (props.favouritesRequest) setPopup({ kind: "favourites" });
  }, [props.favouritesRequest]);

  /** Opens the find bar of a tab, or focuses it again; a bar just opened starts from a one-line selection. */
  const openFind = (tabId: string) => {
    const selection = find.tabId === tabId ? "" : terminals.selection(tabId).trim();
    setFind({
      ...find,
      tabId,
      seq: find.seq + 1,
      query: selection && !selection.includes("\n") ? selection : find.query,
    });
  };
  const closeFind = (refocus: boolean) => {
    const tabId = find.tabId;
    if (!tabId) return;
    setFind({ ...find, tabId: undefined });
    if (refocus) terminals.focus(tabId);
  };

  useEffect(() => {
    if (props.findRequest) openFind(props.findRequest.tabId);
  }, [props.findRequest]);

  const closePopup = (blurred?: boolean) => {
    setPopup(undefined);
    // the keys go back to the agent, unless the user took the focus elsewhere
    const shown = manager.selected();
    if (shown && !blurred) terminals.focus(shown);
  };
  const startFavourite = (favourite: Favourite, mode: StartMode) => {
    if (busy.current) return;
    busy.current = true;
    void props
      .onFavourite(favourite, mode)
      .then((result) => {
        if (typeof result === "object") setPopup({ kind: "locations", state: result });
        else if (result) closePopup();
      })
      .catch((e) => console.error(e))
      .finally(() => {
        busy.current = false;
      });
  };
  const popupElement =
    popup?.kind === "favourites" ? (
      <FavouritesPopup
        favourites={props.favourites}
        anchor={popup.anchor}
        onNewSandbox={() => {
          closePopup();
          props.onNewSandbox();
        }}
        onEditFavourites={() => {
          closePopup();
          props.onEditFavourites();
        }}
        onFavourite={startFavourite}
        onClose={closePopup}
      />
    ) : popup?.kind === "locations" ? (
      <LocationsPopup state={popup.state} services={props.locations} anchor={popup.anchor} onClose={closePopup} />
    ) : null;

  // read before the render's changes reach the page, which may re-create the field
  const fieldFocused = useRef(false);
  fieldFocused.current = !!findField.current && document.activeElement === findField.current;

  // after the render that showed the tab's terminal; a changed layout re-creates the pane elements, which takes
  // the focus out of the terminal. A find bar just opened takes it instead, and keeps it through a layout change.
  useEffect(() => {
    const changed = selected !== focusedTab.current;
    focusedTab.current = selected;
    const field = findField.current;
    if (find.tabId && find.seq !== focusedFind.current && field) {
      focusedFind.current = find.seq;
      field.focus();
      field.select();
      return;
    }
    if (!selected) return;
    if (!changed && field && fieldFocused.current) {
      field.focus();
      return;
    }
    terminals.focus(selected);
  }, [selected, terminals, layout, find.seq]);

  // the find bar closes when its tab is no longer shown in its pane, or its program starts again
  const findTab = tabs.find((tab) => tab.id === find.tabId);
  const findShown = !!findTab && paneOf(panes.root, findTab.id)?.shown === findTab.id;
  const findState = useRef<{ tabId: string; state: string } | undefined>(undefined);
  useEffect(() => {
    const before = findState.current;
    const restarted = before?.tabId === findTab?.id && before?.state !== "starting" && findTab?.state === "starting";
    findState.current = findTab && { tabId: findTab.id, state: findTab.state };
    // a bar of a hidden tab goes with the selection, which focuses a terminal; one closed in place gives the keys back
    if (find.tabId && (!findShown || restarted)) closeFind(findShown && document.activeElement === findField.current);
  });

  useEffect(() => {
    if (!props.restartOffer) return;
    const tab = tabs.find((t) => t.instanceId === props.restartOffer?.instanceId && t.state === "running");
    props.onRestartOfferShown?.();
    if (tab) restart(tab);
  }, [props.restartOffer]);

  if (!tabs.length) {
    return (
      <>
        <EmptyState
          {...props}
          starting={starting}
          onFavourite={startFavourite}
          onMore={(element) => setPopup({ kind: "favourites", anchor: anchorOf(element) })}
        />
        {popupElement}
      </>
    );
  }

  function restart(tab: TabView) {
    // a running sandbox is asked about first; an exited one has no session to lose
    if (tab.state !== "running") {
      manager.restart(tab.id);
      return;
    }
    setQuestion({
      tabId: tab.id,
      whileRunning: true,
      text: restartQuestion(
        tab.config,
        Manager.folderOf(tab),
        changes(tab.staged),
        tab.info?.runtimeEntryCount ?? 0,
        tab.tracking !== undefined,
      ),
      confirm: "Restart",
      onYes: () => manager.restart(tab.id),
    });
  }

  const openSettingsFile = async (tab: TabView, scope: Scope) => {
    const directory = tab.info?.projectPath ?? tab.projectDirectory;
    if (!directory) return;
    try {
      const file = await services.settingsFile(scope, directory);
      if (!file) return;
      if (file.exists) {
        await services.openFile(file.path);
        return;
      }
      setQuestion({
        tabId: tab.id,
        text: `The ${scope} settings file ${file.path} does not exist. Create it from Hole's template?`,
        confirm: "Create",
        onYes: () => {
          void (async () => {
            const created = await services.createSettingsFile(scope, directory);
            if (created) await services.openFile(created.path);
          })().catch((e) => console.error(e));
        },
      });
    } catch (e) {
      // the code did not answer in time; nothing else to tell
      console.error(e);
    }
  };

  // a question or the information of a tab that is gone is not shown
  const shownQuestion =
    question && tabs.some((tab) => tab.id === question.tabId && (!question.whileRunning || tab.state === "running"))
      ? question
      : undefined;
  const informationTab = tabs.find((tab) => tab.id === information);

  const tabOf = (id: string) => tabs.find((tab) => tab.id === id);
  const endDrag = () => {
    setDragging(undefined);
    setDropTarget(undefined);
  };
  /** A drop: the layout changes and the dropped tab is the selected one (and so the one its pane shows). */
  const dropOn = (tabId: string, target: DropTarget | undefined) => {
    endDrag();
    if (!target || !tabs.some((tab) => tab.id === tabId)) return;
    if (target.index !== undefined) panes.moveTo(tabId, target.pane, target.index);
    else if (target.edge) panes.moveToEdge(tabId, target.pane, target.edge);
    // dropped inside its own pane away from the edges: nothing moves
    else if (paneOf(panes.root, tabId)?.id !== target.pane) panes.moveTo(tabId, target.pane, Number.MAX_SAFE_INTEGER);
    else return;
    manager.select(tabId);
    relayout();
  };
  /**
   * A tab pressed with the main button: past a few pixels of movement it is dragged. Pointer events, not HTML drag
   * and drop: in the IDE's web view an HTML drag can be picked up, but nothing accepts its drop.
   */
  const press = (tabId: string, x0: number, y0: number) => {
    let active = false;
    let target: DropTarget | undefined;
    const move = (e: PointerEvent) => {
      if (!active) {
        if (Math.hypot(e.clientX - x0, e.clientY - y0) < DRAG_THRESHOLD) return;
        active = true;
        setDragging(tabId);
      }
      target = dropTargetAt(e.clientX, e.clientY);
      setDropTarget(target);
    };
    const finish = (commit: boolean) => {
      document.removeEventListener("pointermove", move);
      document.removeEventListener("pointerup", up);
      document.removeEventListener("keydown", key, true);
      window.removeEventListener("blur", cancel);
      if (!active) return;
      if (commit) dropOn(tabId, target);
      else endDrag();
    };
    const up = () => finish(true);
    const cancel = () => finish(false);
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      // the terminal would send the Escape to the agent
      e.preventDefault();
      e.stopPropagation();
      finish(false);
    };
    document.addEventListener("pointermove", move);
    document.addEventListener("pointerup", up);
    document.addEventListener("keydown", key, true);
    window.addEventListener("blur", cancel);
  };

  /** A split, or a pane: its tab strip with its own `+`, and the body of the tab it shows. */
  // called as a function, not a component: a component defined in here would remount every render
  function paneTree(node: Node, corner: boolean, first: boolean): JSX.Element {
    if (node.kind === "split") {
      return (
        <div class={`split ${node.direction}`}>
          {node.children.map((child, i) => (
            <Fragment key={child.id}>
              {i > 0 && (
                <div
                  class="divider"
                  onMouseDown={(e) => {
                    e.preventDefault();
                    const container = e.currentTarget.parentElement!;
                    const size = node.direction === "row" ? container.clientWidth : container.clientHeight;
                    let last = node.direction === "row" ? e.clientX : e.clientY;
                    const move = (m: MouseEvent) => {
                      // the button was released outside the window
                      if (m.buttons === 0) {
                        up();
                        return;
                      }
                      const at = node.direction === "row" ? m.clientX : m.clientY;
                      if (size > 0) panes.resize(node.id, i - 1, (at - last) / size);
                      last = at;
                      relayout();
                    };
                    const up = () => {
                      document.removeEventListener("mousemove", move);
                      document.removeEventListener("mouseup", up);
                    };
                    document.addEventListener("mousemove", move);
                    document.addEventListener("mouseup", up);
                  }}
                />
              )}
              <div class="split-child" style={{ flexGrow: node.sizes[i] }}>
                {/* the IDE draws its buttons in the top right corner of the tool window */}
                {paneTree(
                  child,
                  corner && (node.direction === "row" ? i === node.children.length - 1 : i === 0),
                  first && i === 0,
                )}
              </div>
            </Fragment>
          ))}
        </div>
      );
    }
    const pane = node;
    const strip = (
      <div
        class={`tabs${corner ? " corner" : ""}`}
        role="tablist"
      >
        {/* the tool window's name, where the IDE's own tool windows show theirs */}
        {first && (
          <span class="tool-title" aria-hidden="true">
            Hole
          </span>
        )}
        {pane.tabs.map((id, index) => {
          const tab = tabOf(id);
          if (!tab) return null;
          return (
            <TabButton
              key={id}
              tab={tab}
              selected={id === pane.shown}
              focused={id === selected}
              onSelect={() => {
                panes.userSelected();
                manager.select(id);
              }}
              onClose={() => manager.close(id)}
              onMenu={(x, y) => setMenu({ tabId: id, x, y })}
              index={index}
              dragged={id === dragging}
              dropTarget={dragging !== undefined && dropTarget?.pane === pane.id && dropTarget.index === index}
              onPress={(x, y) => press(id, x, y)}
            />
          );
        })}
        <button
          type="button"
          class="tab-action k-ib"
          disabled={starting}
          title="New Sandbox or Favourite"
          aria-label="New Sandbox or Favourite"
          aria-expanded={popup?.kind === "favourites" && popup.pane === pane.id}
          data-popup-anchor=""
          onClick={(e) => {
            if (popup?.kind === "favourites" && popup.pane === pane.id) {
              closePopup();
              return;
            }
            panes.startIn(pane.id);
            setPopup({ kind: "favourites", anchor: anchorOf(e.currentTarget), pane: pane.id });
          }}
        >
          <Icon name="add" />
        </button>
      </div>
    );
    return (
      <div class="pane" key={pane.id} data-pane={pane.id}>
        {strip}
        <div class="pane-body">
          {pane.tabs.map((id) => {
            const tab = tabOf(id);
            if (!tab) return null;
            return (
              <div key={id} class="tab-body" hidden={id !== pane.shown}>
                <Header
                  tab={tab}
                  now={Date.now()}
                  actions={{
                    restart,
                    close: (t) => manager.close(t.id),
                    toggleDocker: (t) => manager.toggleDocker(t.id),
                    toggleUnrestricted: (t) => manager.toggleUnrestricted(t.id),
                    showInformation: (t) => setInformation(t.id),
                    openSettingsFile: (t, scope) => void openSettingsFile(t, scope),
                    network: props.onNetwork,
                    libraries: props.onLibraries,
                  }}
                />
                {/* the find bar beside the terminal's element, whose children xterm.js owns */}
                <div class="terminal-area">
                  <div
                    class="terminal"
                    ref={(element) => {
                      if (element && id === pane.shown) terminals.attach(id, element);
                    }}
                  />
                  {find.tabId === id && id === pane.shown && (
                    <FindBar
                      tabId={id}
                      view={terminals}
                      query={find.query}
                      options={find.options}
                      field={findField}
                      onQuery={(query) => setFind((f) => ({ ...f, query }))}
                      onOptions={(options) => setFind((f) => ({ ...f, options }))}
                      onClose={() => closeFind(true)}
                    />
                  )}
                </div>
              </div>
            );
          })}
          {dragging && dropTarget?.pane === pane.id && dropTarget.index === undefined && (
            // the edge the tab would split, or the whole pane it would join; it takes no pointer events
            <div class={`drop-zone ${dropTarget.edge ?? "center"}`} />
          )}
        </div>
      </div>
    );
  }

  const menuTab = menu && tabOf(menu.tabId);

  return (
    <div class="window">
      {paneTree(panes.root, true, true)}
      {shownQuestion && (
        <QuestionBox>
          <p>{shownQuestion.text}</p>
          <div class="buttons">
            <button type="button" onClick={() => setQuestion(undefined)}>
              Cancel
            </button>
            <button
              type="button"
              class="primary"
              autoFocus
              onClick={() => {
                setQuestion(undefined);
                shownQuestion.onYes();
              }}
            >
              {shownQuestion.confirm}
            </button>
          </div>
        </QuestionBox>
      )}
      {menu && menuTab && (
        <TabMenu
          x={menu.x}
          y={menu.y}
          onClose={() => setMenu(undefined)}
          items={[
            {
              label: "Split Right",
              enabled: panes.canSplit(menu.tabId),
              run: () => panes.split(menu.tabId, "row"),
            },
            {
              label: "Split Down",
              enabled: panes.canSplit(menu.tabId),
              run: () => panes.split(menu.tabId, "column"),
            },
            { label: "Unsplit", enabled: panes.canUnsplit(), run: () => panes.unsplit(menu.tabId) },
            {
              label: "Find in Terminal",
              enabled: true,
              run: () => {
                panes.userSelected();
                manager.select(menu.tabId);
                openFind(menu.tabId);
              },
            },
            { label: "Close", enabled: true, run: () => manager.close(menu.tabId) },
          ]}
          onRun={(run) => {
            setMenu(undefined);
            run();
            relayout();
          }}
        />
      )}
      {informationTab && (
        <Information
          instanceId={informationTab.instanceId}
          copy={services.copy}
          onClose={() => setInformation(undefined)}
        />
      )}
      {popupElement}
    </div>
  );
}
