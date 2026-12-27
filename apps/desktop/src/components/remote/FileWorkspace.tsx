import { useEffect, useRef, useState } from "react";
import { ArrowLeft, ArrowRight, ArrowUp, ChevronDown, File, Folder, RefreshCw, Star, Terminal } from "lucide-react";
import { useTranslation } from "react-i18next";
import { sshListConnections, terminalCwd, type SshConnection } from "../../api";
import { filePanelList } from "../../fileWorkspaceApi";
import { writeClipboardText } from "../../clipboard";
import { observeRemoteTransfers } from "../../remoteTransferObserver";
import { isTransferRequest, operationConnections, type TransferTask } from "../../remoteTransfersApi";
import { Button } from "../shadcn/button";
import { HoverInfo } from "../ui/HoverInfo";
import { Input } from "../shadcn/input";
import { Checkbox } from "../shadcn/checkbox";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { Select, SelectContent, SelectItem, SelectTrigger } from "../shadcn/select";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuLabel, ContextMenuSeparator, ContextMenuTrigger } from "../shadcn/context-menu";
import { RemoteFileProperties } from "./RemoteFileProperties";
import { RemoteFileActionDialog, type RemoteFileAction } from "./RemoteFileActionDialog";
import { endpointKey, orderedEntries, panelStorageKey, stepDirectory, visitDirectory,
  type DirectoryHistory, type FileEndpoint, type FilePanelEntry, type FilePanelListing } from "./filePanelModel";

import { WorkspaceTransfers, type TransferHandle } from "./WorkspaceTransfers";
import { DirectoryPicker } from "./DirectoryPicker";

export interface PanelSelection { endpoint: FileEndpoint; cwd: string; selected: FilePanelEntry[]; entries: FilePanelEntry[] }
interface Props {
  active?: boolean;
  connection: SshConnection;
  onOpenTerminal: (endpoint: FileEndpoint, cwd: string) => void;
  onOpenFile: (endpoint: FileEndpoint, path: string, name: string) => void;
  onAdvancedCopy: (source: PanelSelection, destination: PanelSelection) => void;
  onExternalEdit: (connectionId: string, path: string) => void;
  onExtract: (connectionId: string, path: string, directory: string) => void;
  terminalDirectory?: { endpoint: FileEndpoint; path: string; token: number };
}

export function FileWorkspace(props: Props) {
  const { t } = useTranslation();
  const transfers = useRef<TransferHandle>(null);
  const onCopy = (source: PanelSelection, destination: PanelSelection) => transfers.current?.start(source, destination);
  const [connectionsError, setConnectionsError] = useState("");
  const [savedConnections, setSavedConnections] = useState<SshConnection[]>([]);
  const connections = savedConnections.some(item => item.id === props.connection.id)
    ? savedConnections : [props.connection, ...savedConnections];
  const [leftEndpoint, setLeftEndpoint] = useState<FileEndpoint>({ kind: "local" });
  const [rightEndpoint, setRightEndpoint] = useState<FileEndpoint>({ kind: "ssh", connectionId: props.connection.id });
  const [left, setLeft] = useState<PanelSelection | null>(null);
  const [right, setRight] = useState<PanelSelection | null>(null);
  useEffect(() => { let active = true; void sshListConnections().then(list => { if (active) setSavedConnections(list); }).catch(error => { if (active) setConnectionsError(String(error)); }); return () => { active = false; }; }, []);
  const panel = (side: "left" | "right", endpoint: FileEndpoint, setEndpoint: (endpoint: FileEndpoint) => void, onSelection: (selection: PanelSelection | null) => void) =>
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <EndpointPicker endpoint={endpoint} connections={connections} onChange={next => { setEndpoint(next); if (side === "left") setLeft(null); else setRight(null); }} />
      <FilePanel onCopy={onCopy} key={`${side}:${endpointKey(endpoint)}`} side={side} endpoint={endpoint} destination={side === "left" ? right : left} onSelection={onSelection} {...props} />
    </div>;
  const transferButton = (source: PanelSelection | null, destination: PanelSelection | null, side: "left" | "right") => {
    const label = t(transferLabel(side, leftEndpoint, rightEndpoint));
    return <HoverInfo content={label}>
      <Button size="icon" className="size-9" variant="outline" aria-label={label}
        disabled={!source?.selected.length || !destination || (source.endpoint.kind === "local" && destination.endpoint.kind === "local")}
        onClick={() => source && destination && onCopy(source, destination)}>
        {side === "left" ? <ArrowRight size={17} strokeWidth={1.8} /> : <ArrowLeft size={17} strokeWidth={1.8} />}
      </Button>
    </HoverInfo>;
  };
  return <div className="flex h-full min-h-0 flex-col" data-file-workspace>
    {connectionsError && <p role="alert" className="text-red-500">{connectionsError}</p>}
    <div className="flex min-h-0 flex-1 gap-1 p-2">
      {panel("left", leftEndpoint, setLeftEndpoint, setLeft)}
      <div className="flex shrink-0 flex-col justify-center gap-3 px-1">
        {transferButton(left, right, "left")}
        {transferButton(right, left, "right")}
      </div>
      {panel("right", rightEndpoint, setRightEndpoint, setRight)}
    </div>
    <WorkspaceTransfers ref={transfers} active={props.active ?? true} connectionId={props.connection.id} />
  </div>;
}

function updatesPanel(task: TransferTask, endpoint: FileEndpoint, cwd: string) {
  const { request } = task;
  let target: string;
  if (isTransferRequest(request)) {
    if (request.transfer.direction === "upload") {
      if (endpoint.kind !== "ssh" || endpoint.connectionId !== request.connectionId) return false;
      target = request.transfer.remotePath;
    } else {
      if (endpoint.kind !== "local") return false;
      target = request.transfer.localPath;
    }
  } else if (request.operation === "copy") {
    if (endpoint.kind !== "ssh" || endpoint.connectionId !== request.request.spec.destinationConnectionId) return false;
    target = request.request.spec.destinationPath;
  } else return endpoint.kind === "ssh" && operationConnections(request).includes(endpoint.connectionId);
  const separator = endpoint.kind === "local" && cwd.includes("\\") ? "\\" : "/";
  const prefix = cwd.endsWith(separator) ? cwd : cwd + separator;
  return (target.startsWith(prefix) && !target.slice(prefix.length).includes(separator))
    || cwd === target || cwd.startsWith(target + separator);
}

function transferLabel(side: string, left: FileEndpoint, right: FileEndpoint) {
  if (left.kind === right.kind) return side === "left" ? "remote.files.copyRight" : "remote.files.copyLeft";
  if (side === "left") return left.kind === "local" ? "remote.files.uploadRight" : "remote.files.downloadRight";
  return right.kind === "local" ? "remote.files.uploadLeft" : "remote.files.downloadLeft";
}

function EndpointPicker({ endpoint, connections, onChange }: {
  endpoint: FileEndpoint; connections: SshConnection[]; onChange: (endpoint: FileEndpoint) => void;
}) {
  const { t } = useTranslation();
  const [search, setSearch] = useState("");
  const current = endpointKey(endpoint);
  const query = search.trim().toLocaleLowerCase();
  const options = [
    { value: "local", label: t("remote.files.local") },
    ...connections.map(connection => ({
      value: `ssh:${connection.id}`,
      label: `${connection.name} · ${connection.username}@${connection.host}:${connection.port}${connection.status === "connected" ? "" : ` · ${t("remote.notConnected")}`}`,
    })),
  ];
  const label = options.find(option => option.value === current)?.label ?? t("remote.notConnected");
  return <div className="flex flex-wrap gap-1 pb-2">
    <Input className="h-8 min-w-0 flex-1" aria-label={t("remote.files.endpointSearch")} placeholder={t("remote.files.endpointSearch")} value={search} onChange={event => setSearch(event.target.value)} />
    <Select value={current} onValueChange={value => onChange(value === "local" ? { kind: "local" } : { kind: "ssh", connectionId: value.slice(4) })}>
      <SelectTrigger className="h-8 min-w-0 flex-1" aria-label={t("remote.files.endpoint")} title={label}>
        <span className="min-w-0 truncate text-left">{label}</span>
      </SelectTrigger>
      <SelectContent>
        {options.filter(option => option.value === "local" || option.value === current || option.label.toLocaleLowerCase().includes(query))
          .map(option => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
      </SelectContent>
    </Select>
  </div>;
}

function restorePanel(key: string): { history: DirectoryHistory; favorites: string[]; sort: "name" | "size" | "modified" } {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "null");
    if (Array.isArray(value?.history?.paths) && value.history.paths.length <= 100 && value.history.paths.every((path: unknown) => typeof path === "string" && path.length < 32768) &&
      Number.isInteger(value.history.index) && value.history.index >= 0 && value.history.index < value.history.paths.length) {
      return { history: value.history, favorites: Array.isArray(value.favorites) ? value.favorites.filter((path: unknown) => typeof path === "string" && path.length < 32768).slice(0, 50) : [], sort: ["name", "size", "modified"].includes(value.sort) ? value.sort : "name" };
    }
  } catch { /* Corrupt preferences cannot select another endpoint. */ }
  return { history: { paths: [], index: -1 }, favorites: [], sort: "name" };
}

function FilePanel({ side, endpoint, destination, onSelection, onOpenTerminal, onOpenFile, onCopy, onAdvancedCopy, onExternalEdit, onExtract, terminalDirectory }: Props & {
  onCopy: Props["onAdvancedCopy"];
  side: string; endpoint: FileEndpoint; destination: PanelSelection | null; onSelection: (selection: PanelSelection | null) => void;
}) {
  const { t } = useTranslation();
  const key = panelStorageKey(side, endpoint);
  const [saved] = useState(() => restorePanel(key));
  const [history, setHistory] = useState(saved.history);
  const historyRef = useRef(history); historyRef.current = history;
  const [listing, setListing] = useState<FilePanelListing | null>(null);
  const listingRef = useRef(listing); listingRef.current = listing;
  const [address, setAddress] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [favorites, setFavorites] = useState(saved.favorites);
  const [sort, setSort] = useState(saved.sort);
  const [search, setSearch] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const loading = useRef(false);
  const [properties, setProperties] = useState<string | null>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const [contextEntry, setContextEntry] = useState<FilePanelEntry | null>(null);
  const [action, setAction] = useState<RemoteFileAction | null>(null);
  const generation = useRef(0);
  const load = async (path: string, nextHistory?: DirectoryHistory) => {
    const owner = ++generation.current;
    setMenuOpen(false);
    loading.current = true;
    setBusy(true); setError("");
    try {
      const result = await filePanelList(endpoint, path);
      if (owner !== generation.current) return;
      if (endpointKey(result.endpoint) !== endpointKey(endpoint)) throw new Error("Unexpected endpoint identity");
      setListing(result); setAddress(result.path); setSelected([]);
      setHistory(nextHistory ? { ...nextHistory, paths: nextHistory.paths.map((value, index) => index === nextHistory.index ? result.path : value) } : visitDirectory(historyRef.current, result.path));
    } catch (error) { if (owner === generation.current) setError(String(error)); }
    finally { if (owner === generation.current) { loading.current = false; setBusy(false); } }
  };
  useEffect(() => {
    let active = true;
    void (async () => {
      const initial = saved.history.paths[saved.history.index] ?? (endpoint.kind === "ssh" ? "." : await terminalCwd());
      if (active) await load(initial);
    })().catch(error => { if (active) setError(String(error)); });
    return () => { active = false; generation.current++; };
  }, []);
  useEffect(() => {
    try { localStorage.setItem(key, JSON.stringify({ history, favorites, sort })); } catch { /* Browsing works when preferences are unavailable. */ }
  }, [key, history, favorites, sort]);
  useEffect(() => {
    onSelection(listing && !busy && address === listing.path ? { endpoint, cwd: listing.path, entries: listing.entries, selected: listing.entries.filter(entry => selected.includes(entry.path)) } : null);
  }, [listing, selected, busy, address]);
  useEffect(() => {
    let seen: Set<string> | undefined;
    let refresh = 0;
    const stop = observeRemoteTransfers({ next: snapshot => {
      const finished = snapshot.tasks.filter(task => ["completed", "failed", "cancelled"].includes(task.state));
      const key = (task: TransferTask) => task.id + ":" + task.attempt;
      const current = listingRef.current;
      if (seen && current && finished.some(task => !seen?.has(key(task)) && updatesPanel(task, endpoint, current.path))) {
        window.clearTimeout(refresh);
        refresh = window.setTimeout(() => {
          if (listingRef.current !== current || loading.current) return;
          const owner = ++generation.current;
          void filePanelList(endpoint, current.path).then(next => {
            if (owner !== generation.current || endpointKey(next.endpoint) !== endpointKey(endpoint) || next.path !== current.path) return;
            setListing(next);
            setSelected(paths => paths.filter(path => next.entries.some(entry => entry.path === path)));
          }).catch(e => { if (owner === generation.current) setError(String(e)); });
        }, 120);
      }
      seen = new Set(finished.map(key));
    }, error: error => setError(String(error)) });
    return () => { stop(); window.clearTimeout(refresh); };
  }, []);
  const entries = orderedEntries(listing?.entries ?? [], search, sort);
  const selection = listing?.entries.filter(entry => selected.includes(entry.path)) ?? [];
  const terminalPath = busy ? undefined : listing?.path;
  const isFavorite = !!listing && favorites.includes(listing.path);
  const act = (work: Promise<unknown>) => { void work.catch(error => setError(String(error))); };
  const step = (delta: number) => { const next = stepDirectory(history, delta); const path = next.paths[next.index]; if (path) void load(path, next); };
  const copyNames = () => act(writeClipboardText(selection.map(entry => entry.name).join("\n")));
  const copyPaths = () => act(writeClipboardText(selection.map(entry => entry.path).join("\n")));
  const openEntry = (entry: FilePanelEntry) => {
    if (entry.isSymlink) return;
    if (entry.isDir) void load(entry.path);
    else onOpenFile(endpoint, entry.path, entry.name);
  };
  const contextDirectory = contextEntry?.isDir && !contextEntry.isSymlink ? contextEntry.path : listing?.path;
  return <section className="flex min-h-0 flex-1 flex-col rounded-[14px] border border-border-theme bg-bg-base" aria-label={`${t("remote.files.panel")} ${side}`}>
    <div className="flex items-center gap-1 p-1">
      <Button variant="ghost" size="icon" className="size-6" aria-label={t("remote.files.back")} disabled={busy || history.index <= 0} onClick={() => step(-1)}><ArrowLeft size={15} strokeWidth={1.8} /></Button>
      <Button variant="ghost" size="icon" className="size-6" aria-label={t("remote.files.forward")} disabled={busy || history.index >= history.paths.length - 1} onClick={() => step(1)}><ArrowRight size={15} strokeWidth={1.8} /></Button>
      <Button variant="ghost" size="icon" className="size-6" aria-label={t("remote.files.parent")} disabled={busy || !listing?.parent} onClick={() => listing?.parent && void load(listing.parent)}><ArrowUp size={15} strokeWidth={1.8} /></Button>
      <DirectoryPicker endpoint={endpoint} listing={listing} address={address} onEdit={setAddress} onNavigate={path => void load(path)} />
      <Button variant="ghost" size="icon" className="size-6" aria-label={t("remote.treeRefresh")} disabled={busy} onClick={() => void load(listing?.path ?? address, history)}><RefreshCw size={15} strokeWidth={1.8} className={busy ? "animate-spin" : ""} /></Button>
      <div className="flex shrink-0 items-center">
        <HoverInfo content={t(isFavorite ? "remote.files.unfavorite" : "remote.files.favorite")}>
          <Button variant="ghost" size="icon" className="size-6" aria-label={t("remote.files.favorite")} aria-pressed={isFavorite}
            disabled={!listing || busy}
            onClick={() => listing && setFavorites(previous => previous.includes(listing.path) ? previous.filter(path => path !== listing.path) : [...previous, listing.path].slice(-50))}>
            <Star size={15} strokeWidth={1.8} className={isFavorite ? "fill-current" : ""} />
          </Button>
        </HoverInfo>
        <DropdownMenu>
          <HoverInfo content={t("remote.files.favorites")}>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon" className="size-5" aria-label={t("remote.files.favorites")} disabled={!favorites.length}>
                <ChevronDown size={15} strokeWidth={1.8} />
              </Button>
            </DropdownMenuTrigger>
          </HoverInfo>
          <DropdownMenuContent align="end" motionTone="compact" className="max-w-[min(24rem,90vw)]">
            <div className="max-h-[min(18rem,calc(var(--radix-dropdown-menu-content-available-height)-1rem))] overflow-y-auto overscroll-contain">
              {favorites.map(path => (
                <DropdownMenuItem key={path} className="gap-2" title={path} onSelect={() => void load(path)}>
                  <Folder className="h-3.5 w-3.5 shrink-0" />
                  <span dir="rtl" className="min-w-0 truncate text-left"><bdi dir="auto">{path}</bdi></span>
                </DropdownMenuItem>
              ))}
            </div>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </div>
    <div className="flex flex-wrap items-center gap-1 border-b border-border-theme px-2 pb-2">
      <Input className="h-7 min-w-[90px] flex-1" value={search} onChange={event => setSearch(event.target.value)} aria-label={t("remote.searchFiles")} placeholder={t("remote.searchFiles")} />
      <Select value={sort} onValueChange={value => setSort(value as typeof sort)}>
        <SelectTrigger className="h-7 w-24" aria-label={t("remote.files.sort")}><span>{t(`remote.files.${sort}`)}</span></SelectTrigger>
        <SelectContent>{["name", "size", "modified"].map(value => <SelectItem key={value} value={value}>{t(`remote.files.${value}`)}</SelectItem>)}</SelectContent>
      </Select>
      <Button variant="ghost" size="sm" disabled={!terminalPath} onClick={() => terminalPath && onOpenTerminal(endpoint, terminalPath)}><Terminal className="mr-1 h-3 w-3" />{t("remote.files.openTerminal")}</Button>
      {terminalDirectory && endpointKey(terminalDirectory.endpoint) === endpointKey(endpoint) && <Button variant="ghost" size="sm" onClick={() => void load(terminalDirectory.path)}>{t("remote.files.followTerminal")}</Button>}
    </div>
    {error && <p role="alert" className="break-all px-2 py-1 text-[12px] text-red-500">{error}</p>}
    <ContextMenu open={menuOpen} onOpenChange={setMenuOpen}>
    <ContextMenuTrigger asChild disabled={busy || !listing}>
    <div className="min-h-0 flex-1 overflow-auto p-1" aria-busy={busy} data-file-list data-custom-contextmenu="1" onContextMenu={event => {
      if (busy || !listing) { event.preventDefault(); return; }
      const row = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-file-path]") : null;
      const entry = listing.entries.find(entry => entry.path === row?.dataset.filePath) ?? null;
      setContextEntry(entry);
      setSelected(previous => entry ? previous.includes(entry.path) ? previous : [entry.path] : []);
    }}>
      {entries.map(entry => <div key={entry.path} data-file-path={entry.path} className={`flex items-center gap-1 rounded px-1 text-[12px] ${selected.includes(entry.path) ? "bg-sidebar-highlight" : "hover:bg-ui-tint"}`}>
        <Checkbox className="size-[15px]" aria-label={`${t("remote.files.select")} ${entry.name}`} checked={selected.includes(entry.path)} onCheckedChange={checked => setSelected(previous => checked ? [...previous, entry.path] : previous.filter(path => path !== entry.path))} />
        <Button variant="ghost" className="h-8 min-w-0 flex-1 justify-start gap-2 px-1 text-left text-[12px] font-normal" onClick={() => setSelected([entry.path])} onDoubleClick={() => openEntry(entry)}>
          {entry.isDir ? <Folder size={15} strokeWidth={1.8} className="shrink-0" /> : <File size={15} strokeWidth={1.8} className="shrink-0" />}<span className="min-w-0 flex-1 truncate">{entry.name}{entry.isSymlink ? " ↗" : ""}</span>
          {!entry.isDir && <span className="shrink-0 text-[10px] text-text-secondary">{entry.sizeBytes ?? "?"} B</span>}
        </Button>
      </div>)}
      {busy && !listing && <p role="status" className="p-3 text-[12px] text-text-secondary">{t("remote.files.loading")}</p>}
      {!busy && listing && !entries.length && <p className="p-3 text-[12px] text-text-secondary">{t("remote.noMatch")}</p>}
    </div>
    </ContextMenuTrigger>
    <ContextMenuContent className="max-h-[var(--radix-context-menu-content-available-height)] overflow-y-auto" onCloseAutoFocus={event => event.preventDefault()}>
      <ContextMenuLabel className="max-w-64 truncate">{contextEntry?.name ?? listing?.path}</ContextMenuLabel>
      {contextEntry && <>
        <ContextMenuItem disabled={contextEntry.isSymlink} onSelect={() => openEntry(contextEntry)}>{t(contextEntry.isDir ? "remote.files.openFolder" : "remote.files.preview")}</ContextMenuItem>
        <ContextMenuItem onSelect={copyNames}>{t("remote.files.copyName")}</ContextMenuItem>
        <ContextMenuItem onSelect={copyPaths}>{t("remote.files.copyPath")}</ContextMenuItem>
        {destination && listing && (endpoint.kind !== "local" || destination.endpoint.kind !== "local") && <>
          <ContextMenuItem disabled={address !== listing.path} onSelect={() => onCopy({ endpoint, cwd: listing.path, selected: selection, entries: listing.entries }, destination)}>
            {t(side === "left" ? transferLabel(side, endpoint, destination.endpoint) : transferLabel(side, destination.endpoint, endpoint))}
          </ContextMenuItem>
          {endpoint.kind === "ssh" && destination.endpoint.kind === "ssh" && endpoint.connectionId !== destination.endpoint.connectionId &&
            <ContextMenuItem disabled={address !== listing.path} onSelect={() => onAdvancedCopy({ endpoint, cwd: listing.path, selected: selection, entries: [] }, { ...destination, selected: [], entries: [] })}>{t("remote.files.advancedCopy")}</ContextMenuItem>}
        </>}
        {endpoint.kind === "ssh" && <>
          <ContextMenuItem onSelect={() => setProperties(contextEntry.path)}>{t("remote.properties.title")}</ContextMenuItem>
          <ContextMenuItem disabled={contextEntry.isDir || contextEntry.isSymlink} onSelect={() => onExternalEdit(endpoint.connectionId, contextEntry.path)}>{t("remote.files.externalEdit")}</ContextMenuItem>
          <ContextMenuItem disabled={contextEntry.isDir || contextEntry.isSymlink} onSelect={() => listing && onExtract(endpoint.connectionId, contextEntry.path, listing.path)}>{t("remote.files.extract")}</ContextMenuItem>
          <ContextMenuSeparator />
          <ContextMenuItem onSelect={() => listing && setAction({ kind: "rename", directory: listing.path, entry: contextEntry })}>{t("remote.treeRename")}</ContextMenuItem>
          <ContextMenuItem className="text-red-500" onSelect={() => listing && setAction({ kind: "remove", directory: listing.path, entry: contextEntry })}>{t("remote.treeDelete")}</ContextMenuItem>
        </>}
        <ContextMenuSeparator />
      </>}
      {endpoint.kind === "ssh" && <>
        <ContextMenuItem onSelect={() => contextDirectory && setAction({ kind: "dir", directory: contextDirectory })}>{t("remote.treeNewFolder")}</ContextMenuItem>
        <ContextMenuItem onSelect={() => contextDirectory && setAction({ kind: "file", directory: contextDirectory })}>{t("remote.treeNewFile")}</ContextMenuItem>
        <ContextMenuSeparator />
      </>}
      <ContextMenuItem onSelect={() => contextDirectory && onOpenTerminal(endpoint, contextDirectory)}>{t("remote.files.openTerminal")}</ContextMenuItem>
      <ContextMenuItem onSelect={() => setSelected(entries.map(entry => entry.path))}>{t("contextMenu.selectAll")}</ContextMenuItem>
      <ContextMenuItem onSelect={() => listing && void load(listing.path, history)}>{t("remote.treeRefresh")}</ContextMenuItem>
    </ContextMenuContent>
    </ContextMenu>
    {properties && endpoint.kind === "ssh" && <RemoteFileProperties key={properties} connectionId={endpoint.connectionId} path={properties} onClose={() => setProperties(null)} />}
    {action && endpoint.kind === "ssh" && <RemoteFileActionDialog connectionId={endpoint.connectionId} action={action} onClose={() => setAction(null)} onDone={() => { setAction(null); if (listing) void load(listing.path, history); }} />}
  </section>;
}
