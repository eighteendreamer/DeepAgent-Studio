import { useEffect, useRef, useState } from "react";
import { ChevronDown, HardDrive, House, Monitor, Server } from "lucide-react";
import { useTranslation } from "react-i18next";
import { filePanelList, filePanelRoots, type FilePanelRoots } from "../../fileWorkspaceApi";
import { TreeView, type TreeNode } from "../shadcn/arc/tree-view";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Popover, PopoverContent, PopoverTrigger } from "../shadcn/popover";
import { endpointKey, type FileEndpoint, type FilePanelListing } from "./filePanelModel";

interface Props {
  endpoint: FileEndpoint;
  listing: FilePanelListing | null;
  address: string;
  onEdit: (path: string) => void;
  onNavigate: (path: string) => void;
}

export function DirectoryPicker({ endpoint, listing, address, onEdit, onNavigate }: Props) {
  const { t } = useTranslation();
  const anchor = useRef<HTMLFormElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const title = t("remote.files.directoryTree");
  const navigate = (path: string) => {
    setOpen(false);
    onNavigate(path);
  };
  return <form ref={anchor} className="relative min-w-0 flex-1"
    onSubmit={event => { event.preventDefault(); navigate(address); }}>
    <Input className="h-8 pr-8" aria-label={t("remote.files.path")} value={address}
      onChange={event => onEdit(event.target.value)}
      onKeyDown={event => {
        if (event.altKey && event.key === "ArrowDown") { event.preventDefault(); setOpen(true); }
        if (event.key === "Escape" && listing) onEdit(listing.path);
      }} />
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger ref={trigger} render={<Button type="button" variant="ghost" size="icon"
        className="absolute right-0.5 top-1/2 size-7 -translate-y-1/2 rounded-md text-text-secondary hover:bg-hover-bg"
        aria-label={title} title={title} />}>
        <ChevronDown size={16} strokeWidth={1.8} aria-hidden="true" />
      </PopoverTrigger>
      <PopoverContent anchor={anchor} liquidFrom={trigger} align="start" sideOffset={5} motionTone="compact" aria-label={title}
        className="w-[max(260px,var(--anchor-width))] max-w-[calc(100vw-24px)] rounded-xl">
        <DirectoryTree endpoint={endpoint} listing={listing} onNavigate={navigate} />
      </PopoverContent>
    </Popover>
  </form>;
}

function DirectoryTree({ endpoint, listing, onNavigate }: Pick<Props, "endpoint" | "listing" | "onNavigate">) {
  const { t } = useTranslation();
  const [places, setPlaces] = useState<FilePanelRoots | null>(
    endpoint.kind === "ssh" ? { roots: ["/"], desktop: null, home: null } : null,
  );
  const [error, setError] = useState("");
  const [expanded, setExpanded] = useState<string[]>([]);
  const [directories, setDirectories] = useState(new Map<string, FilePanelListing>());
  const [pending, setPending] = useState(new Set<string>());
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    let cancelled = false;
    if (endpoint.kind === "local") {
      void filePanelRoots().then(result => {
        if (!cancelled) setPlaces(result);
      }).catch(reason => { if (!cancelled) setError(String(reason)); });
    }
    return () => { cancelled = true; alive.current = false; };
  }, [endpoint]);

  async function expand(path: string) {
    if (listing?.path === path || directories.has(path) || pending.has(path)) return;
    setError("");
    setPending(previous => new Set(previous).add(path));
    try {
      const result = await filePanelList(endpoint, path);
      if (!alive.current) return;
      if (endpointKey(result.endpoint) !== endpointKey(endpoint)) throw new Error("Unexpected endpoint identity");
      setDirectories(previous => new Map(previous).set(path, result));
    } catch (reason) {
      if (alive.current) {
        setError(String(reason));
        setExpanded(previous => previous.filter(id => id !== path));
      }
    } finally {
      if (alive.current) setPending(previous => { const next = new Set(previous); next.delete(path); return next; });
    }
  }

  function directory(path: string, label: string, root = false): TreeNode {
    const result = path === listing?.path ? listing : directories.get(path);
    const children = expanded.includes(path) && result
      ? result.entries.filter(item => item.isDir && !item.isSymlink)
        .sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }))
        .map(item => directory(item.path, item.name))
      : [];
    return {
      id: path, label, loading: pending.has(path), children,
      icon: root ? (endpoint.kind === "local" ? <HardDrive size={16} /> : <Server size={16} />) : undefined,
    };
  }

  return <div className="custom-scrollbar max-h-[min(340px,var(--available-height))] overflow-y-auto overscroll-contain py-1">
    {places && (places.home || places.desktop) && <div className="mx-2 mb-1 flex gap-1 border-b border-border-theme py-1">
      {(["home", "desktop"] as const).map(key => {
        const path = places[key];
        const Icon = key === "home" ? House : Monitor;
        return path && <Button key={key} type="button" variant="ghost" size="sm" className="h-7 gap-2 rounded-md px-2 text-xs"
          onClick={() => onNavigate(path)} title={path}><Icon className="size-3.5" />{t(`remote.files.${key}`)}</Button>;
      })}
    </div>}
    {error && <p role="alert" className="break-all px-3 py-1 text-xs text-destructive">{error}</p>}
    {!places && !error && <p role="status" className="p-3 text-xs text-text-secondary">{t("remote.files.loading")}</p>}
    {places && <TreeView separateDisclosure aria-label={t("remote.files.directoryTree")}
      nodes={places.roots.map(path => directory(path, path, true))}
      selectedId={listing?.path ?? null} expandedIds={expanded}
      onExpandedChange={next => {
        setExpanded(next);
        for (const path of next) if (!expanded.includes(path)) void expand(path);
      }}
      onSelect={node => onNavigate(node.id)} />}
  </div>;
}
