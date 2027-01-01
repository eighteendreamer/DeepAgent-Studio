import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Braces, ChevronRight, ChevronsDownUp, Clipboard, Clock, Copy, Crosshair, Database, DatabasePlus, Eye,
  FilePlus2, FileText, FolderClosed, Hash, KeyRound, Layers3, LayoutGrid, ListTree, Pencil, Plus, RefreshCw,
  Regex, ScrollText, Search, Table2, Trash2, Unplug, Zap, type LucideIcon,
} from "lucide-react";
import { ContextMenu, type ContextMenuItem } from "../arc/context-menu/context-menu";
import { Button } from "../shadcn/button";
import { writeClipboardText } from "../../clipboard";
import { message } from "../message";
import { EngineIcon } from "./EngineIcon";
import { address, isSql, type Connection } from "./connections";
import { catalog } from "./catalog";
import type { ObjectKind, ObjectNode } from "./objects";

export type Action = "open" | "disconnect" | "view" | "edit" | "refresh" | "query" | "createDb" | "delete";
interface Props {
  connections: Connection[];
  current?: Connection;
  trees: Map<string, ObjectNode[]>;
  active?: ObjectNode;
  onNew: () => void;
  onSelect: (connection: Connection) => void;
  onObject: (connection: Connection, node: ObjectNode) => void;
  onAction: (action: Action, connection: Connection) => void;
}

const icons: Partial<Record<ObjectKind, LucideIcon>> = {
  database: Database, schema: Layers3, tables: LayoutGrid, views: Eye, materialized: Eye, procedures: ScrollText,
  functions: Braces, triggers: Zap, events: Clock, queries: FolderClosed, table: Table2, collections: FileText,
  indexes: Hash, keys: KeyRound, sequences: ListTree,
};

export function ConnectionList({ connections, current, trees, active, onNew, onSelect, onAction, onObject }: Props) {
  const { t } = useTranslation();
  const [filter, setFilter] = useState("");
  const [regex, setRegex] = useState(false);
  const [onlyOpen, setOnlyOpen] = useState(false);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [folded, setFolded] = useState<Set<string>>(new Set());
  const [focus, setFocus] = useState("");
  const list = useRef<HTMLElement>(null);
  const match = useMemo(() => {
    try {
      const pattern = regex ? new RegExp(filter, "i") : null;
      return (name: string) => pattern ? pattern.test(name) : name.toLowerCase().includes(filter.toLowerCase());
    } catch { return null; }
  }, [filter, regex]);

  function toggle(id: string) {
    setExpanded(old => {
      const next = new Set(old);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
  }
  function act(action: Action, c: Connection) {
    if (action === "open" || action === "disconnect") {
      setFolded(old => { const next = new Set(old); next.delete(c.id); return next; });
      setFocus(c.id);
    }
    onAction(action, c);
  }
  function locate() {
    if (!current) return;
    setFilter(""); setOnlyOpen(false);
    const target = active?.id ?? current.id;
    setFocus(target);
    setFolded(old => { const next = new Set(old); next.delete(current.id); return next; });
    if (active) {
      const parents = new Set<string>();
      function find(node: ObjectNode): boolean {
        if (node.id === target) return true;
        if (!node.children?.some(find)) return false;
        parents.add(node.id);
        return true;
      }
      trees.get(current.id)?.some(find);
      setExpanded(old => new Set([...old, ...parents]));
    }
    requestAnimationFrame(() => list.current?.querySelector<HTMLElement>("[data-focused=true]")?.scrollIntoView({ block: "nearest" }));
  }
  async function copy(value: string) {
    try { await writeClipboardText(value); message.success(t("database.copied")); }
    catch { message.error(t("plugins.files.copyError")); }
  }
  function items(c: Connection): ContextMenuItem[] {
    const item = (id: Action, Icon: LucideIcon, disabled = false, separatorBefore = false): ContextMenuItem =>
      ({ id, label: t(id === "edit" ? "database.menuEdit" : "database." + id), icon: <Icon size={16} />, disabled, separatorBefore, onSelect: () => act(id, c) });
    return [
      item("open", Zap, c.opened), item("disconnect", Unplug, !c.opened),
      item("view", Eye, false, true), item("edit", Pencil), item("refresh", RefreshCw, !c.opened),
      item("query", FilePlus2, !c.opened || !isSql(c.engine)), item("createDb", DatabasePlus, !c.opened || !isSql(c.engine)),
      { id: "name", icon: <Clipboard size={16} />, separatorBefore: true, label: t("database.copyName"), onSelect: () => copy(c.name) },
      { id: "address", icon: <Copy size={16} />, label: t("database.copyAddress"), onSelect: () => copy(address(c)) },
      { ...item("delete", Trash2, false, true), destructive: true },
    ];
  }
  const label = (node: ObjectNode) => node.name ?? t("database.objects." + node.kind);
  function matches(node: ObjectNode): boolean {
    return !!match?.(label(node)) || !!node.children?.some(matches);
  }
  function branch(c: Connection, node: ObjectNode, depth: number, filtering: boolean) {
    const Icon = icons[node.kind] ?? FolderClosed;
    const open = filtering || expanded.has(node.id);
    const children = node.children ?? [];
    const expandable = children.length > 0;
    function activate() {
      setFocus(node.id);
      if (expandable) toggle(node.id);
      if (node.kind === "queries") act("query", c);
      else onObject(c, node);
    }
    return <div key={node.id}>
      <button className="db-tree-row" data-kind={node.kind} data-focused={focus === node.id}
        aria-expanded={expandable ? open : undefined} title={label(node)} style={{ paddingLeft: 4 + 16 * depth }}
        onClick={event => { if (event.detail < 2) activate(); }}>
        <ChevronRight size={14} className={expandable ? "db-arrow" : "invisible"} />
        <Icon size={14} className="db-node-icon" /><span className="truncate">{label(node)}</span>
        {!node.name && <small>{node.kind === "queries" && c.options.query ? 1 : children.length}</small>}
      </button>
      {open && children.map(child => !filtering || matches(child) ? branch(c, child, depth + 1, filtering && !match?.(label(child))) : null)}
    </div>;
  }
  const visible = connections.filter(c => (!onlyOpen || c.opened) && (!filter || match?.(c.name) || trees.get(c.id)?.some(matches)));
  return <>
    <div className="database-create shrink-0 px-3">
      <Button variant="outline" aria-haspopup="dialog" className="h-10 w-full rounded-xl shadow-none" onClick={onNew}>
        <Plus className="sidebar-main-icon" />{t("database.new")}
      </Button>
    </div>
    <div className="db-tree-tools">
      <div><Search size={14} /><input value={filter} type="search" aria-label={t("database.searchTree")} placeholder={t("database.searchTree")}
        aria-invalid={!match} onChange={event => setFilter(event.target.value)} />
        <button aria-pressed={regex} title={t("database.regex")} aria-label={t("database.regex")} onClick={() => setRegex(!regex)}><Regex size={14} /></button>
      </div>
      <button title={t("database.locate")} aria-label={t("database.locate")} disabled={!current} onClick={locate}><Crosshair size={15} /></button>
      <button title={t("database.collapse")} aria-label={t("database.collapse")} onClick={() => { setExpanded(new Set()); setFolded(new Set(connections.filter(c => c.opened).map(c => c.id))); setFilter(""); }}><ChevronsDownUp size={16} /></button>
      <button aria-pressed={onlyOpen} title={t("database.onlyOpen")} aria-label={t("database.onlyOpen")} onClick={() => setOnlyOpen(!onlyOpen)}><i className="db-status" /></button>
    </div>
    <section ref={list} className="database-connections min-h-0 flex-1 overflow-auto pb-3" aria-label={t("database.all")}
      onKeyDown={event => {
        if (!["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(event.key)) return;
        const rows = Array.from(event.currentTarget.querySelectorAll<HTMLButtonElement>(".db-tree-row"));
        const index = rows.indexOf(event.target as HTMLButtonElement);
        if (index < 0) return;
        event.preventDefault();
        const row = rows[index];
        if (event.key === "ArrowDown" || event.key === "ArrowUp") rows[index + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
        else if (row.getAttribute("aria-expanded") === String(event.key === "ArrowLeft")) {
          if (row.dataset.connection) row.parentElement?.querySelector<HTMLButtonElement>(".db-disclosure")?.click();
          else row.click();
        }
      }}>
      {!visible.length && <p className="p-4 text-center text-xs text-text-secondary">{t(!match ? "database.badRegex" : connections.length ? "database.noMatches" : "database.noConnections")}</p>}
      {visible.map(c => {
        const filtering = !!filter && !match?.(c.name);
        const open = c.opened && (filtering || !folded.has(c.id));
        const arrow = () => c.opened ? setFolded(old => {
          const next = new Set(old);
          if (open) next.add(c.id); else next.delete(c.id);
          return next;
        }) : act("open", c);
        const switchState = () => act(c.opened ? "disconnect" : "open", c);
        return <div className="db-connection" key={c.id} data-open={c.opened}>
          <ContextMenu label={c.name} items={items(c)}>
            <div className="db-tree-root">
              <button className="db-disclosure" aria-label={t(open ? "database.fold" : "database.expand", { name: c.name })}
                aria-expanded={open} onClick={arrow}><ChevronRight size={14} className="db-arrow" /></button>
              <button className="db-tree-row" data-connection={c.id} aria-current={current?.id === c.id ? "page" : undefined}
                title={catalog[c.engine].name + " · " + address(c) + " · " + t(c.opened ? "database.preview" : "database.offline")}
                aria-expanded={open} data-focused={focus === c.id} aria-haspopup="menu"
                onClick={event => { if (event.detail === 0) switchState(); else { setFocus(c.id); onSelect(c); } }}
                onDoubleClick={switchState}>
                <EngineIcon engine={c.engine} size={15} /><span className="truncate">{c.name}</span>
                <i className="db-status" aria-label={t(c.opened ? "database.preview" : "database.offline")} />
              </button>
            </div>
          </ContextMenu>
          {open && trees.get(c.id)?.map(node => !filtering || matches(node) ? branch(c, node, 1, filtering && !match?.(label(node))) : null)}
        </div>;
      })}
    </section>
  </>;
}
