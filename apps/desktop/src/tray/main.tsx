import { useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ChevronRight, MessageSquareText, Power, SquarePen } from "lucide-react";
import { bootstrapTheme } from "../theme/themeBootstrap";
import "../theme/fonts/fonts.css";
import { SpringSurface } from "../components/ui/SpringSurface";
import { popupLayout, rowHeight, type Rect } from "./layout";
import "./tray.css";

type Row = { id: string; title: string; project: string };
type MenuData = {
  serial: number;
  area: Rect;
  labels: Record<"recent" | "more" | "new_chat" | "feedback" | "exit", string>;
  rows: Row[];
};
type Action = "new" | "feedback" | "exit" | { session: string };
const position = ({ x, y, width, height }: Rect) => ({ left: x, top: y, width, height });

function TrayMenu({ area, serial, labels, rows }: MenuData) {
  const [expanded, setExpanded] = useState(false);
  const more = useRef<HTMLButtonElement>(null);
  const history = useRef<HTMLDivElement>(null);
  const focusHistory = useRef(false);
  const timer = useRef<number | undefined>(undefined);
  const main = useRef<HTMLDivElement>(null);
  const layout = popupLayout(area, rows.length, expanded);
  const cancelCollapse = () => window.clearTimeout(timer.current);
  const delayCollapse = () => {
    cancelCollapse();
    timer.current = window.setTimeout(() => setExpanded(false), 260);
  };
  const choose = (action: Action | null) => {
    void invoke("tray_popup_action", { serial, action }).catch(error => console.error("Tray action failed", error));
  };

  useLayoutEffect(() => { main.current?.focus({ preventScroll: true }); }, []);

  useLayoutEffect(() => {
    const { left, top, width, height } = layout;
    void invoke("tray_popup_layout", { serial, bounds: { left, top, width, height } })
      .catch(error => console.error("Tray positioning failed", error));
    if (expanded && focusHistory.current) history.current?.querySelector("button")?.focus();
    focusHistory.current = false;
    return cancelCollapse;
  }, [serial, expanded]);

  function openHistory(keyboard: boolean) {
    cancelCollapse();
    if (expanded && keyboard) history.current?.querySelector("button")?.focus();
    focusHistory.current = keyboard;
    setExpanded(true);
  }

  function onKey(event: KeyboardEvent<HTMLDivElement>) {
    const { key, target } = event;
    if (key === "Escape" || (key === "ArrowLeft" && expanded)) {
      if (expanded) {
        setExpanded(false);
        more.current?.focus();
      } else choose(null);
    } else if (key === "ArrowRight" && target === more.current) {
      openHistory(true);
    } else if (["ArrowDown", "ArrowUp", "Home", "End", "Tab"].includes(key)) {
      const panel = event.currentTarget;
      const items = Array.from(panel.querySelectorAll<HTMLButtonElement>("button"));
      const current = items.indexOf(target as HTMLButtonElement);
      const previous = key === "ArrowUp" || (key === "Tab" && event.shiftKey);
      const index = key === "Home" ? 0 : key === "End" ? items.length - 1
        : previous ? (current <= 0 ? items.length - 1 : current - 1) : (current + 1) % items.length;
      items[index]?.focus();
      if (panel !== history.current && items[index] !== more.current) setExpanded(false);
    } else return;
    event.preventDefault();
  }

  const conversation = (row: Row) => (
    <button key={row.id} role="menuitem" onClick={() => choose({ session: row.id })}>
      <span className="title">{row.title}</span>
      <span className="project">{row.project}</span>
    </button>
  );

  return <div className="tray" onContextMenu={event => event.preventDefault()}
    onPointerDown={event => { if (event.target === event.currentTarget) choose(null); }}>
    <div className="panel ui-menu-surface" role="menu" aria-label="DeepAgent Studio"
      tabIndex={-1} ref={main}
      style={position(layout.main)} onKeyDown={onKey}>
      {rows.length > 0 && <>
        <div className="heading">{labels.recent}</div>
        {rows.slice(0, 3).map(conversation)}
        <button ref={more} role="menuitem" aria-haspopup="menu" aria-expanded={expanded}
          onPointerEnter={() => openHistory(false)}
          onPointerLeave={delayCollapse}
          onClick={event => openHistory(event.detail === 0)}>
          {labels.more}<ChevronRight className="chevron" />
        </button>
        <hr />
      </>}
      <button role="menuitem" onClick={() => choose("new")}><SquarePen />{labels.new_chat}</button>
      <button role="menuitem" onClick={() => choose("feedback")}><MessageSquareText />{labels.feedback}</button>
      <hr />
      <button role="menuitem" onClick={() => choose("exit")}><Power />{labels.exit}</button>
    </div>
    {layout.history && <SpringSurface className="panel history" ref={history}
      reveal="menu" data-state="open" data-side={layout.leftward ? "left" : "right"}
      role="menu" aria-label={labels.more} onKeyDown={onKey}
      onPointerEnter={cancelCollapse} onPointerLeave={delayCollapse}
      style={position(layout.history)}>
      {rows.map(conversation)}
    </SpringSurface>}
  </div>;
}

const root = createRoot(document.getElementById("root")!);
document.documentElement.style.setProperty("--row-height", rowHeight + "px");
void getCurrentWebview().listen<MenuData>("deepagent:tray-open", ({ payload }) => {
  bootstrapTheme();
  root.render(<TrayMenu key={payload.serial} {...payload} />);
}).then(() => invoke("tray_popup_ready")).catch(error => console.error("Tray popup unavailable", error));
