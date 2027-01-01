import { useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import {
  ArrowDown, ArrowUp, ChevronDown, ChevronLeft, ChevronRight, Columns3, Database, DatabaseZap,
  KeyRound, PanelRightClose, PanelRightOpen, Pencil, Plus, Search, Table2, X,
} from "lucide-react";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { HoverInfo } from "../ui/HoverInfo";
import { cn } from "../shadcn/utils";
import { ConnectionDialog } from "./ConnectionDialog";
import { demo, tables, type Connection, type PreviewTable } from "./preview";
import "./database.css";

export interface DatabaseProps {
  sidebar: HTMLElement | null;
  onSelect: () => void;
}

const pageSize = 20;

export default function DatabaseView({ sidebar, onSelect }: DatabaseProps) {
  const { t } = useTranslation();
  const [connections, setConnections] = useState([demo]);
  const [current, setCurrent] = useState(demo);
  const [table, setTable] = useState(tables[0]);
  const [expanded, setExpanded] = useState(true);
  const [actions, setActions] = useState<HTMLDivElement | null>(null);
  const [dialog, setDialog] = useState<"new" | "edit" | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [showInfo, setShowInfo] = useState(true);
  const infoLabel = t(showInfo ? "database.hideInfo" : "database.showInfo");
  const preview = current === demo;
  const [record, setRecord] = useState<(string | number)[] | null>(null);

  function select(connection: Connection, nextTable = table) {
    setCurrent(connection);
    setTable(nextTable);
    setRecord(null);
    onSelect();
  }

  return <>
    {sidebar && createPortal(<>
      <div className="sidebar-primary-action px-3">
        <Button variant="ghost" aria-haspopup="dialog" className="sidebar-create-button w-full justify-start px-2.5 text-text-secondary hover:bg-sidebar-highlight hover:text-text-base"
          onClick={event => { trigger.current = event.currentTarget; setDialog("new"); }}>
          <Plus className="sidebar-main-icon" />{t("database.new")}
        </Button>
      </div>
      <h2 className="sidebar-section-heading flex shrink-0 items-center px-[22px]">{t("database.all")}</h2>
      <div className="min-h-0 overflow-y-auto px-3 pb-3">
        {connections.map(connection => <div key={connection.name}>
          <Button variant="ghost" aria-expanded={connection === demo ? expanded : undefined}
            aria-current={connection === current && !preview ? "page" : undefined}
            className={cn("h-[34px] w-full justify-start px-2.5 hover:bg-sidebar-highlight", connection === current && !preview && "bg-sidebar-highlight")}
            onClick={() => {
              if (connection === demo) {
                setExpanded(!preview || !expanded);
                if (preview) return;
              }
              select(connection);
            }}>
            <Database size={16} className={connection === current ? "text-primary" : "text-text-secondary"} />
            <span className="flex-1 truncate text-left">{connection.name}</span>
            {connection === demo && <ChevronDown size={14} className={cn("text-text-secondary", !expanded && "-rotate-90")} />}
          </Button>
          {connection === demo && expanded && <div className="database-tree">
            {tables.map(item => {
              const active = preview && item === table;
              return <Button key={item.name} variant="ghost" aria-current={active ? "page" : undefined}
                className={cn("h-[34px] w-full justify-start pl-[34px] pr-2 font-normal hover:bg-sidebar-highlight",
                  active ? "bg-sidebar-highlight text-text-base" : "text-text-secondary")}
                onClick={() => select(demo, item)}>
                <Table2 size={15} /><span className="truncate">{item.name}</span>
              </Button>;
            })}
          </div>}
        </div>)}
      </div>
    </>, sidebar)}
    <section className="database-view flex h-full min-w-0 flex-col text-sm text-text-base" aria-label={t("sidebar.database")}>
      <header className="database-toolbar flex shrink-0 items-center gap-3 border-b border-border-theme px-4 py-3">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          <Database className="shrink-0 text-text-secondary" size={16} />
          <HoverInfo content={current.database} side="bottom">
            <span className="truncate text-text-secondary">{current.database}</span>
          </HoverInfo>
          {preview && <>
            <ChevronRight className="shrink-0 text-text-secondary" size={14} />
            <strong className="shrink-0 font-semibold">{table.name}</strong>
          </>}
          <span className="shrink-0 rounded-md bg-ui-tint px-2 py-0.5 text-xs text-text-secondary">{t(preview ? "database.sample" : "database.offline")}</span>
        </div>
        <div className="database-actions flex items-center gap-2" ref={setActions} />
        <HoverInfo content={infoLabel} side="bottom">
          <Button variant="ghost" size="icon" aria-label={infoLabel} aria-expanded={showInfo} onClick={() => setShowInfo(!showInfo)}>
            {showInfo ? <PanelRightClose size={16} /> : <PanelRightOpen size={16} />}
          </Button>
        </HoverInfo>
      </header>
      <div className="database-body relative flex min-h-0 flex-1">
        {preview ? <TableBrowser key={table.name} actions={actions} table={table} record={record}
          onRecord={row => { setRecord(row); if (row) setShowInfo(true); }} /> :
          <div className="m-auto flex min-w-0 flex-col items-center gap-3 px-6 text-center">
            <DatabaseZap size={30} className="text-text-secondary" />
            <strong className="max-w-full truncate text-base">{current.name}</strong>
            <p className="text-text-secondary">{t("database.offlineHint")}</p>
            <Button variant="outline" size="sm" onClick={event => { trigger.current = event.currentTarget; setDialog("edit"); }}>
              <Pencil size={15} />{t("database.edit")}
            </Button>
          </div>}
        {showInfo && <aside className="database-info shrink-0 overflow-y-auto border-l border-border-theme bg-bg-base" aria-label={t("database.info")}>
          {record && <section>
            <div className="flex items-center justify-between">
              <h3>{t("database.record")}</h3>
              <Button size="icon" variant="ghost" aria-label={t("common.close")} onClick={() => setRecord(null)}><X size={16} /></Button>
            </div>
            <dl>{table.columns.map((column, index) => <div key={column.name}><dt>{column.name}</dt><dd>{record[index]}</dd></div>)}</dl>
          </section>}
          {preview && !record && <section>
            <h3><Table2 size={16} />{t("database.tableInfo")}</h3>
            <dl>
              <div><dt>{t("database.table")}</dt><dd>{table.name}</dd></div>
              <div><dt>{t("database.rowCount")}</dt><dd>{table.rows.length}</dd></div>
              <div><dt>{t("database.fieldCount")}</dt><dd>{table.columns.length}</dd></div>
            </dl>
          </section>}
          <section>
            <h3><Database size={16} />{t("database.connection")}</h3>
            <dl>
              <div><dt>{t("database.name")}</dt><dd>{current.name}</dd></div>
              <div><dt>{t("database.engine")}</dt><dd>{current.engine}</dd></div>
              <div><dt>{t("database.host")}</dt><dd>{current.host}:{current.port}</dd></div>
              <div><dt>{t("database.db")}</dt><dd>{current.database}</dd></div>
              {current.username && <div><dt>{t("database.username")}</dt><dd>{current.username}</dd></div>}
            </dl>
          </section>
          {preview && !record && <section>
            <h3><Columns3 size={16} />{t("database.fields")}</h3>
            <dl>{table.columns.map(column => <div key={column.name}>
              <dt className="flex items-center gap-1.5 !text-text-base">{column.name}
                {column.primary && <KeyRound size={13} aria-label={t("database.primary")} className="text-amber-700 dark:text-amber-400" />}
              </dt><dd className="font-mono text-xs text-text-secondary">{column.type}</dd>
            </div>)}</dl>
          </section>}
        </aside>}
      </div>
    </section>
    {dialog && <ConnectionDialog connection={dialog === "edit" ? current : undefined} connections={connections}
      trigger={trigger} onClose={() => setDialog(null)} onSave={connection => {
        setConnections(dialog === "edit" ? connections.map(item => item === current ? connection : item) : [...connections, connection]);
        setDialog(null);
        select(connection);
        setShowInfo(true);
      }} />}
  </>;
}

function TableBrowser({ actions, table, record, onRecord }: {
  actions: HTMLElement | null;
  table: PreviewTable;
  record: (string | number)[] | null;
  onRecord: (row: (string | number)[] | null) => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const [structure, setStructure] = useState(false);
  const [sort, setSort] = useState({ index: -1, ascending: true });
  const [page, setPage] = useState(0);
  const search = query.trim().toLowerCase();
  const rows = table.rows.filter(row => row.some(value => String(value).toLowerCase().includes(search)));
  if (sort.index >= 0) rows.sort((a, b) =>
    String(a[sort.index]).localeCompare(String(b[sort.index]), undefined, { numeric: true }) * (sort.ascending ? 1 : -1));
  const start = page * pageSize;
  const end = Math.min(start + pageSize, rows.length);
  function changePage(index: number) {
    setPage(index);
    onRecord(null);
  }
  return <div className="flex min-h-0 min-w-0 flex-1 flex-col">
    {actions && createPortal(<>
      {!structure && <div className="relative min-w-0 flex-1">
        <Search size={15} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-text-secondary" />
        <Input type="search" value={query} aria-label={t("database.search")} placeholder={t("database.search")}
          className="h-8 rounded-lg pl-8 pr-2 shadow-none" onChange={event => { setQuery(event.target.value); changePage(0); }} />
      </div>}
      <div className="flex shrink-0 gap-0.5 rounded-[10px] bg-ui-tint p-0.5">
        {[false, true].map(mode => <Button key={String(mode)} variant="ghost" aria-pressed={structure === mode}
          className="h-7 gap-1.5 rounded-lg px-2.5 text-[13px] text-text-secondary aria-pressed:bg-bg-base aria-pressed:text-text-base aria-pressed:shadow-sm"
          onClick={() => { setStructure(mode); onRecord(null); }}>
          {mode ? <Columns3 size={15} /> : <Table2 size={15} />}{t(mode ? "database.structure" : "database.data")}
        </Button>)}
      </div>
    </>, actions)}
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
