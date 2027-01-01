import tokens from "../shadcn/arc/control-tokens.module.css";
import { useContext, useEffect, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import {
  ArrowDown, ArrowUp, ChevronLeft, ChevronRight, Columns3, Database, DatabaseZap,
  KeyRound, PanelRightClose, PanelRightOpen, Pencil, Plus, RotateCcw, Table2, X,
} from "lucide-react";
import { Button } from "../shadcn/button";
import { HoverInfo } from "../ui/HoverInfo";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";
import { cn } from "../shadcn/utils";
import { ResizablePanel, ResizablePanels } from "../arc/resizable-panels/resizable-panels";
import { RESIZABLE_LAYOUT_PRESETS } from "../arc/resizable-panels/layout-presets";
import { TagInput } from "../arc/tag-input/tag-input";
import { DropdownMenu } from "../arc/dropdown-menu/dropdown-menu";
import { message } from "../message";
import { ConnectionDialog, type PickerPreferences } from "./ConnectionDialog";
import { ConnectionActionDialog, type DialogAction } from "./ConnectionActionDialog";
import { ConnectionList, type Action } from "./ConnectionList";
import type { PreviewTable } from "./preview";
import { catalog } from "./catalog";
import { connectionTree, leaves, type ObjectNode } from "./objects";
import { address, type Connection } from "./connections";
import "./database.css";

export interface DatabaseProps {
  sidebar: HTMLElement | null;
  onSelect: () => void;
}

const pageSize = 20;
interface ViewState { tags: string[]; active?: string; database?: string }
type Popup = { action: "new" } | { action: "edit"; connection: Connection } | { action: DialogAction; connection: Connection };

export default function DatabaseView({ sidebar, onSelect }: DatabaseProps) {
  const { t } = useTranslation();
  const visible = useContext(SurfaceVisibility);
  const [connections, setConnections] = useState<Connection[]>([]);
  const [selected, setSelected] = useState("");
  const current = connections.find(c => c.id === selected);
  const [preferences, setPreferences] = useState<PickerPreferences>({ favorites: [], list: false });
  const trees = useMemo(() => new Map(connections.filter(c => c.opened).map(c => [c.id, connectionTree(c)])), [connections]);
  const objects = useMemo(() => leaves(trees.get(selected) ?? []), [trees, selected]);
  const [views, setViews] = useState<Record<string, ViewState>>({});
  const view = views[selected];
  const tags = (view?.tags ?? []).filter(id => objects.some(node => node.id === id));
  const active = objects.find(node => node.id === view?.active);
  const database = view?.database ?? active?.database ?? trees.get(selected)?.[0]?.database;
  const table = active?.table;
  const preview = current?.opened;
  const tagName = (id: string) => {
    const node = objects.find(item => item.id === id);
    if (!node) return "";
    return objects.some(other => other.name === node.name && other.id !== id && tags.includes(other.id))
      ? node.database + "." + node.name : node.name!;
  };
  const [structure, setStructure] = useState(false);
  const [reset, setReset] = useState(0);
  const [popup, setPopup] = useState<Popup | null>(null);
  const [showInfo, setShowInfo] = useState(false);
  const [record, setRecord] = useState<(string | number)[] | null>(null);
  const [selectedNode, setSelectedNode] = useState<ObjectNode | null>(null);
  const infoLabel = t(showInfo ? "database.hideInfo" : "database.showInfo");

  useEffect(() => { if (!visible) setPopup(null); }, [visible]);

  function select(connection: Connection, revealInfo = true) {
    setSelected(connection.id);
    setStructure(false);
    setRecord(null);
    setSelectedNode(null);
    if (revealInfo) setShowInfo(true);
  }
  function save(connection: Connection) {
    setConnections(list => list.some(item => item.id === connection.id)
      ? list.map(item => item.id === connection.id ? connection : item) : [...list, connection]);
    setPopup(null);
    select(connection, false);
  }
  function act(action: Action, connection: Connection) {
    if (action === "open" || action === "disconnect") {
      save({ ...connection, opened: action === "open" });
      if (action === "disconnect") clearView(connection.id);
    } else if (action === "refresh") {
      select(connection, false);
      setReset(n => n + 1);
      message.info(t("database.refreshed"));
    } else setPopup({ action, connection });
  }
  function confirm(action: DialogAction, c: Connection, value: string) {
    if (action === "delete") {
      const remaining = connections.filter(item => item.id !== c.id);
      setConnections(remaining);
      clearView(c.id);
      if (selected === c.id) {
        setSelected(remaining[0]?.id ?? "");
        setRecord(null);
        setStructure(false);
        setSelectedNode(null);
      }
    } else if (action === "query") {
      save({ ...c, options: { ...c.options, query: value } });
      message.success(t("database.draftSaved"));
    } else if (action === "createDb") {
      save({ ...c, previewDatabases: [...(c.previewDatabases ?? []), value] });
    }
    setPopup(null);
  }
  function clearView(id: string) {
    setViews(old => { const next = { ...old }; delete next[id]; return next; });
  }
  function pick(id: string | undefined, nextTags = tags) {
    const node = objects.find(item => item.id === id);
    setViews(old => ({ ...old, [selected]: { tags: nextTags, active: id, database: node?.database ?? database } }));
    setRecord(null);
    setSelectedNode(node ?? null);
  }
  function openObject(c: Connection, node: ObjectNode) {
    if (c.id !== selected || node.table) select(c);
    setSelectedNode(node);
    setShowInfo(true);
    setViews(old => {
      const prior = old[c.id] ?? { tags: [] };
      const tags = node.table && !prior.tags.includes(node.id) ? [...prior.tags, node.id] : prior.tags;
      return { ...old, [c.id]: { tags, database: node.database, active: node.table ? node.id : prior.active } };
    });
    if (node.table) onSelect();
  }
  const toggle = <HoverInfo content={infoLabel} side="bottom">
    <Button variant="ghost" size="icon" aria-label={infoLabel} aria-expanded={showInfo} onClick={() => setShowInfo(!showInfo)}>
      {showInfo ? <PanelRightClose size={16} /> : <PanelRightOpen size={16} />}
    </Button>
  </HoverInfo>;
  return <>
    {sidebar && createPortal(<ConnectionList connections={connections} current={current} trees={trees} active={active} onSelect={select} onObject={openObject}
      onNew={() => setPopup({ action: "new" })} onAction={act} />, sidebar)}
    <section className={cn(tokens.tokens, "database-view h-full min-w-0 text-sm text-text-base")} aria-label={t("sidebar.database")}>
      <ResizablePanels label={t("sidebar.database")}>
        <ResizablePanel id="database-data-pane" label={t("database.tables")} defaultSize={RESIZABLE_LAYOUT_PRESETS.database.dataShare} minSize={300}>
          <header className="database-toolbar flex shrink-0 items-center gap-2 border-b border-border-theme">
            <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
              {[false, true].map(mode => <Button key={String(mode)} variant="ghost" disabled={!table}
                aria-pressed={!!table && structure === mode} className="rounded-lg px-3 aria-pressed:bg-ui-tint-strong"
                onClick={() => { setStructure(mode); setRecord(null); }}>
                {mode ? <Columns3 size={16} /> : <Table2 size={16} />}{t(mode ? "database.structure" : "database.data")}
              </Button>)}
              <span className="mx-1 h-5 w-px shrink-0 bg-border-theme" />
              <Button variant="ghost" disabled={!table} className="rounded-lg px-3"
                onClick={() => { setReset(n => n + 1); setStructure(false); setRecord(null); }}>
                <RotateCcw size={16} />{t("database.reset")}
              </Button>
              <Button variant="ghost" disabled={!current} className="rounded-lg px-3" aria-haspopup="dialog"
                onClick={() => current && act("edit", current)}>
                <Pencil size={16} />{t("database.edit")}
              </Button>
            </div>
            {!showInfo && toggle}
          </header>
          <section className="database-table-panel flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden" aria-label={t("database.tables")}>
            {preview && objects.length > 0 && <nav className="flex shrink-0 items-center gap-2 border-b border-border-theme px-3 py-1" aria-label={t("database.tables")}>
              <TagInput label={t("database.tables")} value={tags} active={active?.id} displayName={tagName} icon={<Table2 size={14} />}
                onPick={pick} removeLabel={id => t("database.closeTable", { name: tagName(id) })}
                onValueChange={next => {
                  pick(active && !next.includes(active.id)
                    ? next[Math.min(tags.indexOf(active.id), next.length - 1)] : active?.id, next);
                }} />
              <DropdownMenu label="" ariaLabel={t("database.openTable")} icon={<Plus size={16} />}
                className="db-table-add" popupClassName={tokens.tokens + " db-options"}
                items={objects.filter(node => node.database === database).map(node => ({
                  label: node.name!, icon: <Table2 size={15} />, onSelect: () => openObject(current, node),
                }))} />
            </nav>}
            {table ? <TableBrowser key={active!.id + reset} table={table} structure={structure} record={record}
              onRecord={row => { setRecord(row); }} /> :
              <div className="m-auto flex min-w-0 max-w-full flex-col items-center gap-3 px-6 text-center">
                <DatabaseZap size={30} className="text-text-secondary" />
                <strong className="max-w-full truncate text-base">{current?.name}</strong>
                <p className="text-text-secondary">{t(!current ? "database.noConnections" : preview ? "database.chooseTable" : "database.offlineHint")}</p>
                {current?.opened && current.options.query && <pre className="max-w-full whitespace-pre-wrap break-all text-left">{current.options.query}</pre>}
              </div>}
          </section>
        </ResizablePanel>
        <ResizablePanel id="database-info-pane" label={t("database.info")} defaultSize={RESIZABLE_LAYOUT_PRESETS.database.infoShare} minSize={166} maxSize={520}
          collapsible collapsed={!showInfo} onCollapsedChange={collapsed => setShowInfo(!collapsed)}>
          <div className="database-toolbar flex shrink-0 items-center justify-end border-b border-border-theme">{showInfo && toggle}</div>
          <aside className="database-info min-h-0 flex-1 overflow-y-auto" aria-label={t("database.info")}>
            {selectedNode?.table && table && record && <section>
              <div className="flex items-center justify-between">
                <h3>{t("database.record")}</h3>
                <Button size="icon" variant="ghost" aria-label={t("common.close")} onClick={() => setRecord(null)}><X size={16} /></Button>
              </div>
              <dl>{table.columns.map((column, index) => <div key={column.name}><dt>{column.name}</dt><dd>{record[index]}</dd></div>)}</dl>
            </section>}
            {selectedNode?.table && table && !record && <section>
              <h3><Table2 size={16} />{t("database.tableInfo")}</h3>
              <dl>
                <div><dt>{t("database.table")}</dt><dd>{table.name}</dd></div>
                <div><dt>{t("database.rowCount")}</dt><dd>{table.rows.length}</dd></div>
                <div><dt>{t("database.fieldCount")}</dt><dd>{table.columns.length}</dd></div>
              </dl>
            </section>}
            {selectedNode?.kind === "database" && current && <section>
              <h3><Database size={16} />{t("database.connection")}</h3>
              <dl>
                <div><dt>{t("database.name")}</dt><dd>{current.name}</dd></div>
                <div><dt>{t("database.engine")}</dt><dd>{catalog[current.engine].name}</dd></div>
                <div><dt>{t("database.host")}</dt><dd>{address(current)}</dd></div>
                {(active?.database || database || current.database) && <div><dt>{t("database.db")}</dt><dd>{active?.database || database || current.database}</dd></div>}
                <div><dt>{t("database.state")}</dt><dd>{t(current.opened ? "database.preview" : "database.offline")}</dd></div>
                {current.previewDatabases?.map(name => <div key={name}><dt>{t("database.previewDb")}</dt><dd>{name}</dd></div>)}
                {current.username && <div><dt>{t("database.username")}</dt><dd>{current.username}</dd></div>}
              </dl>
            </section>}
            {selectedNode && !selectedNode.table && selectedNode.kind !== "database" && <section>
              <h3><Database size={16} />{t("database.objectInfo")}</h3>
              <dl>
                <div><dt>{t("database.objectType")}</dt><dd>{t("database.objects." + selectedNode.kind)}</dd></div>
                {selectedNode.name && <div><dt>{t("database.name")}</dt><dd>{selectedNode.name}</dd></div>}
                <div><dt>{t("database.objectCount")}</dt><dd>{selectedNode.children?.length ?? 0}</dd></div>
              </dl>
            </section>}
            {selectedNode?.table && table && !record && <section>
              <h3><Columns3 size={16} />{t("database.fields")}</h3>
              <dl>{table.columns.map(column => <div key={column.name}>
                <dt className="flex items-center gap-1.5 !text-text-base">{column.name}
                  {column.primary && <KeyRound size={13} aria-label={t("database.primary")} className="text-amber-700 dark:text-amber-400" />}
                </dt><dd className="font-mono text-xs text-text-secondary">{column.type}</dd>
              </div>)}</dl>
            </section>}
          </aside>
        </ResizablePanel>
      </ResizablePanels>
    </section>
    {visible && popup && (popup.action === "new" || popup.action === "edit"
      ? <ConnectionDialog connection={popup.action === "edit" ? popup.connection : undefined} connections={connections}
        preferences={preferences} onPreferences={setPreferences}
        onSave={save} onClose={() => setPopup(null)} />
      : <ConnectionActionDialog action={popup.action} connection={popup.connection} onClose={() => setPopup(null)}
        onConfirm={value => confirm(popup.action, popup.connection, value)} />)}
  </>;
}

function TableBrowser({ structure, table, record, onRecord }: {
  structure: boolean;
  table: PreviewTable;
  record: (string | number)[] | null;
  onRecord: (row: (string | number)[] | null) => void;
}) {
  const { t } = useTranslation();
  const [sort, setSort] = useState({ index: -1, ascending: true });
  const [page, setPage] = useState(0);
  const rows = [...table.rows];
  if (sort.index >= 0) rows.sort((a, b) =>
    String(a[sort.index]).localeCompare(String(b[sort.index]), undefined, { numeric: true }) * (sort.ascending ? 1 : -1));
  const start = page * pageSize;
  const end = Math.min(start + pageSize, rows.length);
  function changePage(index: number) {
    setPage(index);
    onRecord(null);
  }
  return <div className="flex min-h-0 min-w-0 flex-1 flex-col">
    <div className="database-grid min-h-0 flex-1 overflow-auto" key={structure ? "structure" : page}>
      {structure ? <table aria-label={t("database.structure")}>
        <thead><tr><th>#</th><th>{t("database.field")}</th><th>{t("database.type")}</th><th>{t("database.primary")}</th></tr></thead>
        <tbody>{table.columns.map((column, index) => <tr key={column.name}>
          <td>{index + 1}</td><td>{column.name}</td><td>{column.type}</td><td>{column.primary ? "PRIMARY KEY" : "—"}</td>
        </tr>)}</tbody>
      </table> : <table aria-label={table.name}>
        <thead><tr><th>#</th>{table.columns.map((column, index) => <th key={column.name}
          aria-sort={sort.index === index ? sort.ascending ? "ascending" : "descending" : "none"}>
          <button className="flex h-full w-full items-center gap-1.5" onClick={() => {
            setSort({ index, ascending: sort.index !== index || !sort.ascending });
            changePage(0);
          }}>
            {column.primary && <KeyRound size={13} className="text-amber-700 dark:text-amber-400" />}{column.name}
            {sort.index === index && (sort.ascending ? <ArrowUp size={13} /> : <ArrowDown size={13} />)}
          </button>
        </th>)}</tr></thead>
        <tbody>{rows.slice(start, end).map((row, i) => <tr key={row[0]} tabIndex={0} aria-selected={record === row}
          onClick={() => onRecord(row)} onKeyDown={event => {
            if (event.key === "Enter" || event.key === " ") { event.preventDefault(); onRecord(row); }
          }}>
          <td>{start + i + 1}</td>
          {row.map((value, j) => <td key={table.columns[j].name}>
            {table.columns[j].name === "status" && <span className={cn("mr-2 inline-block size-1.5 rounded-full align-middle",
              value === "active" ? "bg-emerald-500" : "bg-text-secondary")} />}
            {value}
          </td>)}
        </tr>)}</tbody>
      </table>}
      {!structure && !rows.length && <p className="py-16 text-center text-text-secondary">{t("database.noResults")}</p>}
    </div>
    <footer className="flex h-10 shrink-0 items-center justify-between gap-2 border-t border-border-theme px-3 text-xs tabular-nums text-text-secondary">
      {structure ? t("database.columns", { count: table.columns.length }) : <>
        <span>{t("database.range", { start: rows.length ? start + 1 : 0, end, total: rows.length })}</span>
        <div className="flex items-center gap-1">
          <Button size="icon" variant="ghost" disabled={!page} aria-label={t("database.previous")} onClick={() => changePage(page - 1)}><ChevronLeft size={16} /></Button>
          {page + 1} / {Math.max(1, Math.ceil(rows.length / pageSize))}
          <Button size="icon" variant="ghost" disabled={end >= rows.length} aria-label={t("database.next")} onClick={() => changePage(page + 1)}><ChevronRight size={16} /></Button>
        </div>
      </>}
    </footer>
  </div>;
}
