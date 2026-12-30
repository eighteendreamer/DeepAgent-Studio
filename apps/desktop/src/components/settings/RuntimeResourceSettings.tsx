import { Check, Download, Ellipsis, FolderOpen, HardDrive, Package, PackageCheck, RefreshCw, Search, X } from "lucide-react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  peekRuntimeList,
  runtimeCancel,
  runtimeCatalog,
  runtimeSnapshot,
  runtimeInstall,
  runtimeList,
  runtimeMigrateResources,
  runtimeProgressSubscribe,
  runtimeRoots,
  runtimeSetDefault,
  runtimeUninstall,
  PLUGINS_CHANGED_EVENT,
} from "../../api";
import type { RuntimeProgress, RuntimeRoots, RuntimeStatus } from "../../types";
import { message } from "../message";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { Input } from "../shadcn/input";
import { Progress } from "../shadcn/progress";
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from "../shadcn/item";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "../shadcn/tooltip";

const groups = ["runtime", "languageServer", "computerControl", "speech", "media", "other"] as const;
type ResourceGroup = typeof groups[number];

const resourceVisuals: Partial<Record<string, readonly [ResourceGroup, string]>> = {
  "node": ["runtime", new URL("../../runtime-logos/node.svg", import.meta.url).href],
  "python": ["runtime", new URL("../../runtime-logos/python.svg", import.meta.url).href],
  "java": ["runtime", new URL("../../runtime-logos/temurin.png", import.meta.url).href],
  "speech-model": ["speech", new URL("../../runtime-logos/whisper.png", import.meta.url).href],
  "speech-engine": ["speech", new URL("../../runtime-logos/whisper-cpp.jpg", import.meta.url).href],
  "speech-vad": ["speech", new URL("../../runtime-logos/whisper.png", import.meta.url).href],
  "speech-speaker": ["speech", new URL("../../runtime-logos/whisper.png", import.meta.url).href],
  "speech-speaker-segmentation": ["speech", new URL("../../runtime-logos/whisper.png", import.meta.url).href],
  "video-media-tools": ["media", new URL("../../runtime-logos/ffmpeg.ico", import.meta.url).href],
  "doc-convert": ["media", new URL("../../runtime-logos/pandoc.svg", import.meta.url).href],
  "pdf-render": ["media", new URL("../../runtime-logos/chromium.svg", import.meta.url).href],
  "office-suite": ["media", new URL("../../runtime-logos/libreoffice.png", import.meta.url).href],
};

const languageServerLogos: Partial<Record<string, string>> = {
  "lsp-rust": new URL("../../runtime-logos/rust-analyzer.png", import.meta.url).href,
  "lsp-typescript": new URL("../../runtime-logos/typescript.svg", import.meta.url).href,
  "lsp-python": new URL("../../runtime-logos/pyright.png", import.meta.url).href,
  "lsp-java": new URL("../../runtime-logos/eclipse.png", import.meta.url).href,
};

function resourceVisual(runtime: RuntimeStatus): readonly [ResourceGroup, string?] {
  if (runtime.capability === "language-server") return ["languageServer", languageServerLogos[runtimeFamily(runtime)]];
  return resourceVisuals[runtime.capability] ?? ["other"];
}

function runtimeFamily(runtime: RuntimeStatus): string {
  return runtime.family ?? (runtime.capability === "language-server" ? runtime.id : runtime.capability);
}

type ActiveDownload = { started: boolean; ready: boolean; cancelRequested: boolean };

function unavailableReason(runtime: RuntimeStatus) {
  if (runtime.installed) return undefined;
  if (!runtime.available_for_platform) return "unavailable";
}

function managedInstalled(runtime: RuntimeStatus): boolean {
  return runtime.managed_installed ?? (runtime.installed && runtime.install_source !== "system" && runtime.install_source !== "fallback");
}

function systemAvailable(runtime: RuntimeStatus): boolean {
  return runtime.system_available ?? runtime.install_source === "system";
}

const filters = ["all", "installed", "notInstalled", "downloading"] as const;
type ResourceFilter = typeof filters[number];
const outlineButton = "preference-action";

type RuntimeFamily = {
  key: string;
  variants: RuntimeStatus[];
  selected: RuntimeStatus;
  managed: RuntimeStatus | null;
  installed: RuntimeStatus | null;
  system: RuntimeStatus | null;
  downloading: boolean;
};

function formatBytes(bytes: number, unknownLabel = "Unknown size"): string {
  if (bytes === 0) return "0 B";
  if (!Number.isFinite(bytes) || bytes < 0) return unknownLabel;
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
}

function runtimeProgressPercent(progress?: RuntimeProgress): number | null {
  if (!progress?.total || progress.total <= 0) return null;
  return Math.min(100, Math.round((progress.downloaded / progress.total) * 100));
}

function RuntimePath({ path }: { path: string }) {
  const [open, setOpen] = useState(false);
  const touch = useRef(false);
  const popup = useRef<HTMLDivElement>(null);
  return (
    <Tooltip open={open} onOpenChange={(next, details) => {
      // The compatibility mouseleave following a tap must not dismiss its own hint.
      if (!next && touch.current && details.reason === "trigger-hover") return;
      if (!next) touch.current = false;
      setOpen(next);
    }}>
      <TooltipTrigger render={<span tabIndex={0} />} className="block truncate rounded-md font-mono"
        closeOnClick={false}
        onPointerDown={event => { touch.current = event.pointerType === "touch"; }}
        onClick={() => { if (touch.current) setOpen(true); }}
        onPointerMove={event => {
          if (!open || !popup.current || event.pointerType === "touch") return;
          touch.current = false;
          const bounds = event.currentTarget.getBoundingClientRect();
          const fraction = (event.clientX - bounds.left) / bounds.width - 0.5;
          popup.current.style.setProperty("--path-shift", `${fraction * 18}px`);
          popup.current.style.setProperty("--path-tilt", `${fraction * 2}deg`);
        }}>
        {path}
      </TooltipTrigger>
      <TooltipContent ref={popup} className="runtime-path-tooltip max-w-[min(360px,90vw)] break-all">{path}</TooltipContent>
    </Tooltip>
  );
}

function mergeRuntimeSelections(items: RuntimeStatus[], current: Record<string, string>) {
  const next = { ...current };
  const families = new Map<string, RuntimeStatus[]>();
  for (const item of items) {
    const family = runtimeFamily(item);
    families.set(family, [...(families.get(family) ?? []), item]);
  }
  for (const [family, variants] of families) {
    if (next[family] && variants.some(item => item.id === next[family])) continue;
    const recommended = [...variants].sort((a, b) => b.version.localeCompare(a.version, undefined, { numeric: true }));
    next[family] = variants.find(item => item.is_default)?.id
      ?? variants.find(item => managedInstalled(item))?.id
      ?? recommended.find(item => systemAvailable(item))?.id
      ?? recommended[0]?.id;
  }
  return next;
}

export function RuntimeResourceSettings() {
  const { t } = useTranslation();
  const resourceName = (runtime: RuntimeStatus) =>
    t(`settings.resources.names.${runtime.id}`, { defaultValue: runtime.name });
  const groupLabel = (group: ResourceGroup) => t("settings.resources.groups." + group);
  const filterLabel = (filterKey: ResourceFilter) => t("settings.resources.filters." + filterKey);
  const [initial] = useState(peekRuntimeList);
  const [runtimes, setRuntimes] = useState<RuntimeStatus[]>(initial ?? []);
  const [roots, setRoots] = useState<RuntimeRoots | null>(null);
  const [loading, setLoading] = useState(!initial);
  const [unverified, setUnverified] = useState(!initial);
  const [installingIds, setInstallingIds] = useState<Set<string>>(new Set());
  const activeDownloads = useRef(new Map<string, ActiveDownload>());
  const [cancellingIds, setCancellingIds] = useState<Set<string>>(new Set());
  const [committingIds, setCommittingIds] = useState<Set<string>>(new Set());
  const [failedIds, setFailedIds] = useState<Set<string>>(new Set());
  const [uninstallTarget, setUninstallTarget] = useState<RuntimeStatus | null>(null);
  const [uninstalling, setUninstalling] = useState(false);
  const [selectedIds, setSelectedIds] = useState(() => mergeRuntimeSelections(initial ?? [], {}));
  const [filter, setFilter] = useState<ResourceFilter>("all");
  const [query, setQuery] = useState("");
  const [progress, setProgress] = useState<Record<string, RuntimeProgress>>({});
  const refreshSequence = useRef(0);

  const refresh = async (force = false, opening = false) => {
    const sequence = ++refreshSequence.current;
    void runtimeRoots().then(value => {
      if (sequence === refreshSequence.current) setRoots(value);
    }).catch(error => console.error("runtime roots failed:", error));
    if (opening && initial) return;
    setLoading(true);
    try {
      let items = opening ? await runtimeSnapshot().catch(error => {
        console.warn("runtime snapshot unavailable, reading resource list:", error);
        return null;
      }) : null;
      if (sequence !== refreshSequence.current) return;
      if (opening && !items) {
        // Only a cold miss needs a searchable placeholder catalog.
        void runtimeCatalog().then(catalog => {
          if (sequence === refreshSequence.current) setRuntimes(current => current.length ? current : catalog);
        }).catch(error => console.error("runtime catalog failed:", error));
      }
      items ??= await runtimeList(force);
      if (sequence !== refreshSequence.current) return;
      setUnverified(false);
      setRuntimes(items);
      setSelectedIds(current => mergeRuntimeSelections(items, current));
      setFailedIds(ids => new Set([...ids].filter(id =>
        !items.some(item => item.id === id && item.installed),
      )));
    } catch (e) {
      if (sequence !== refreshSequence.current) return;
      console.error("runtime resources failed:", e);
        message.error(t("settings.resources.errors.load"));
    } finally {
      if (sequence === refreshSequence.current) setLoading(false);
    }
  };

  useEffect(() => {
    void refresh(false, true);
    if (typeof window === "undefined") return;
    const reload = () => void refresh();
    window.addEventListener(PLUGINS_CHANGED_EVENT, reload);
    return () => {
      ++refreshSequence.current;
      window.removeEventListener(PLUGINS_CHANGED_EVENT, reload);
    };
  }, []);

  const interruptDownload = async (runtime: RuntimeStatus, transfer: ActiveDownload) => {
    try {
      const cancelled = await runtimeCancel(runtime.id);
      if (!cancelled && activeDownloads.current.get(runtime.id) === transfer) {
        setCommittingIds((ids) => new Set(ids).add(runtime.id));
      }
    } catch (error) {
      console.error("runtime_cancel failed:", error);
      if (activeDownloads.current.get(runtime.id) === transfer) {
        transfer.cancelRequested = false;
        message.error(t("settings.resources.errors.cancel", { name: resourceName(runtime) }));
      }
    } finally {
      if (activeDownloads.current.get(runtime.id) === transfer) {
        setCancellingIds((ids) => new Set([...ids].filter((id) => id !== runtime.id)));
      }
    }
  };

  const installRuntime = async (runtime: RuntimeStatus) => {
    if (activeDownloads.current.has(runtime.id)) return;
    const transfer = { started: false, ready: false, cancelRequested: false };
    activeDownloads.current.set(runtime.id, transfer);
    setInstallingIds((ids) => new Set(ids).add(runtime.id));
    setFailedIds((ids) => new Set([...ids].filter((id) => id !== runtime.id)));
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await runtimeProgressSubscribe(runtime.id, (p) => {
        if (!transfer.started || activeDownloads.current.get(runtime.id) !== transfer) return;
        if (!transfer.ready) {
          transfer.ready = true;
          if (transfer.cancelRequested) void interruptDownload(runtime, transfer);
        }
        setProgress((prev) => ({ ...prev, [runtime.id]: p }));
      });
      if (transfer.cancelRequested) {
        message.info(t("settings.resources.status.downloadCancelled", { name: resourceName(runtime) }));
        return;
      }
      transfer.started = true;
      const installed = await runtimeInstall(runtime.id);
      if (installed.id !== runtime.id || !installed.installed) {
        throw new Error(t("settings.resources.errors.installVerification"));
      }
      setRuntimes((items) => items.map((item) => item.id === installed.id ? installed : item));
      setFailedIds((ids) => new Set([...ids].filter((id) => id !== runtime.id)));
      const result = runtime.maintenance === "repair" ? t("settings.resources.status.repaired") : runtime.maintenance === "update" ? t("settings.resources.status.updated") : t("settings.resources.status.installed");
      message.success(resourceName(runtime) + " " + result);
      refresh();
    } catch (error) {
      const reason = error instanceof Error ? error.message : String(error);
      if (reason === "download cancelled") {
        message.info(t("settings.resources.status.downloadCancelled", { name: resourceName(runtime) }));
      } else {
        console.error("runtime_install failed:", error);
        setFailedIds((ids) => new Set(ids).add(runtime.id));
        message.error(t("settings.resources.errors.install", { name: resourceName(runtime), reason }));
      }
    } finally {
      unlisten?.();
      activeDownloads.current.delete(runtime.id);
      setCancellingIds((ids) => new Set([...ids].filter((id) => id !== runtime.id)));
      setCommittingIds((ids) => new Set([...ids].filter((id) => id !== runtime.id)));
      setInstallingIds((ids) => new Set([...ids].filter((id) => id !== runtime.id)));
      setProgress((prev) => {
        const next = { ...prev };
        delete next[runtime.id];
        return next;
      });
    }
  };

  const uninstallRuntime = async (runtime: RuntimeStatus) => {
    setUninstalling(true);
    try {
      if (await runtimeUninstall(runtime.id)) {
        // Drop the removed path even if the follow-up read fails. The backend
        // reconciles any remaining fallback or system installation below.
        setRuntimes(items => items.map(item => item.id === runtime.id ? {
          ...item, managed_installed: false, installed: systemAvailable(item),
          install_path: null, install_source: systemAvailable(item) ? "system" : null,
          actual_size_bytes: undefined, maintenance: undefined, installed_version: undefined,
        } : item));
        message.success(t("settings.resources.status.uninstalled", { name: resourceName(runtime) }));
      } else {
        message.info(t("settings.resources.status.nothingToUninstall", { name: resourceName(runtime) }));
      }
      setFailedIds((ids) => new Set([...ids].filter((id) => id !== runtime.id)));
      setUninstallTarget(null);
      refresh();
    } catch (error) {
      console.error("runtime_uninstall failed:", error);
      message.error(t("settings.resources.errors.uninstall", { name: resourceName(runtime) }));
    } finally {
      setUninstalling(false);
    }
  };

  const revealRuntime = async (runtime: RuntimeStatus) => {
    if (!runtime.install_path) return;
    try {
      await revealItemInDir(runtime.install_path);
    } catch (error) {
      console.error("reveal runtime failed:", error);
      message.error(t("settings.resources.errors.reveal", { name: resourceName(runtime) }));
    }
  };

  const cancelRuntime = (runtime: RuntimeStatus) => {
    const transfer = activeDownloads.current.get(runtime.id);
    if (!transfer || transfer.cancelRequested) return;
    transfer.cancelRequested = true;
    setCancellingIds((ids) => new Set(ids).add(runtime.id));
    if (transfer.ready) void interruptDownload(runtime, transfer);
  };

  const migrateResources = async () => {
    ++refreshSequence.current;
    setLoading(true);
    try {
      const items = await runtimeMigrateResources();
      setRuntimes(items);
      setUnverified(false);
      setRoots(await runtimeRoots());
      message.success(t("settings.resources.status.migrated"));
    } catch (e) {
      console.error("runtime_migrate_resources failed:", e);
      message.error(t("settings.resources.errors.migrate"));
    } finally {
      setLoading(false);
    }
  };

  const setDefaultRuntime = async (runtime: RuntimeStatus) => {
    try {
      await runtimeSetDefault(runtime.id);
      setSelectedIds(current => ({ ...current, [runtimeFamily(runtime)]: runtime.id }));
      message.success(t("settings.resources.status.defaultSet", { name: resourceName(runtime), version: runtime.version }));
      refresh();
    } catch (error) {
      console.error("runtime_set_default failed:", error);
      message.error(t("settings.resources.errors.defaultSet", { name: resourceName(runtime) }));
    }
  };

  const families = useMemo<RuntimeFamily[]>(() => {
    const grouped = new Map<string, RuntimeStatus[]>();
    for (const runtime of runtimes) {
      const family = runtimeFamily(runtime);
      grouped.set(family, [...(grouped.get(family) ?? []), runtime]);
    }
    return [...grouped.entries()].map(([key, variants]) => {
      const choice = variants.find(item => item.id === selectedIds[key])
        ?? variants.find(item => item.is_default)
        ?? variants.find(item => item.managed_installed)
        ?? variants.find(item => item.system_available)
        ?? variants[0];
      const installed = variants.find(item => managedInstalled(item)) ?? null;
      const selected = filter === "installed" && installed && !managedInstalled(choice) ? installed : choice;
      const managed = managedInstalled(selected) ? selected : null;
      const system = variants.find(item => systemAvailable(item)) ?? null;
      return { key, variants, selected, managed, installed, system, downloading: variants.some(item => installingIds.has(item.id)) };
    });
  }, [runtimes, selectedIds, installingIds, filter]);
  const byFilter: Record<ResourceFilter, RuntimeFamily[]> = {
    all: families,
    installed: unverified ? [] : families.filter((family) => family.installed !== null),
    notInstalled: unverified ? [] : families.filter((family) => family.installed === null && !family.downloading),
    downloading: families.filter((family) => family.downloading),
  };
  const installedSize = runtimes
    .filter(managedInstalled)
    .reduce((bytes, runtime) => bytes + (runtime.actual_size_bytes ?? runtime.size_bytes ?? 0), 0);
  const needle = query.trim().toLowerCase();
  const visibleRuntimes = byFilter[filter].filter((family) =>
    family.variants.some(runtime => {
      const [group] = resourceVisual(runtime);
      return [resourceName(runtime), runtime.name, runtime.id, runtime.version, group, groupLabel(group)]
        .some(value => value.toLowerCase().includes(needle));
    }),
  );

  return (
    <TooltipProvider>
      <div className="mb-12 space-y-5">
        <header className="flex flex-wrap items-center justify-between gap-3">
          <h1>{t("settings.tabs.resources")}</h1>
          <div className="flex flex-wrap items-center gap-2">
            {!!roots?.fallback_roots.length && (
              <Button variant="outline" size="sm" className={outlineButton} onClick={migrateResources} disabled={loading || installingIds.size > 0 || uninstalling}>
                <Download aria-hidden="true" className="size-3.5" />
                {t("settings.resources.actions.migrate")}
              </Button>
            )}
            <Button variant="outline" size="sm" className={outlineButton} onClick={() => refresh(true)} disabled={loading}>
              <RefreshCw aria-hidden="true" className={`size-3.5 ${loading ? "motion-safe:animate-spin" : ""}`} />
              {t("settings.resources.actions.refresh")}
            </Button>
          </div>
        </header>

        <dl className="preference-card resource-summary" data-app-surface="card" aria-label={t("settings.resources.summary.title")}>
          <div>
            <dt><PackageCheck size={15} aria-hidden />{t("settings.resources.summary.installed")}</dt>
            <dd>{unverified ? "…" : byFilter.installed.length} / {families.length}</dd>
          </div>
          <div>
            <dt><HardDrive size={15} aria-hidden />{t("settings.resources.summary.size")}</dt>
            <dd>{unverified ? "…" : formatBytes(installedSize, t("settings.resources.summary.unknownSize"))}</dd>
          </div>
          <div>
            <dt><Download size={15} aria-hidden />{t("settings.resources.summary.downloading")}</dt>
            <dd>{t("settings.resources.summary.itemCount", { count: byFilter.downloading.length })}</dd>
          </div>
          <div className="col-span-full">
            <dt className="sr-only">{t("settings.resources.summary.installRatio")}</dt>
            <dd className="h-1.5 overflow-hidden rounded-full bg-hover-bg">
              <div className="h-full rounded-full bg-primary motion-safe:transition-[width] motion-safe:duration-300"
                style={{ width: (!unverified && runtimes.length ? byFilter.installed.length / runtimes.length * 100 : 0) + "%" }} />
            </dd>
          </div>
          {roots?.active_root && (
            <div className="col-span-full flex min-w-0 items-center gap-3">
              <dt><FolderOpen size={15} aria-hidden /><span className="sr-only">{t("settings.resources.summary.storageLocation")}</span></dt>
              <dd className="min-w-0">
                <RuntimePath path={roots.active_root} />
              </dd>
            </div>
          )}
        </dl>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <div role="group" aria-label={t("settings.resources.filters.ariaLabel")} className="preference-tabs flex flex-wrap gap-0.5 rounded-[14px] bg-hover-bg p-1">
            {filters.map((entry) => (
              <Button key={entry} aria-pressed={filter === entry} size="sm" variant="ghost"
                className="h-[30px] gap-1.5 rounded-[10px] px-3.5 text-[13px] text-text-secondary aria-pressed:bg-elevated-bg aria-pressed:text-text-base"
                onClick={() => setFilter(entry)}>
                {filterLabel(entry)}<span className="tabular-nums opacity-65">{unverified && (entry === "installed" || entry === "notInstalled") ? "…" : byFilter[entry].length}</span>
              </Button>
            ))}
          </div>
          <div className="relative min-w-40 max-w-52 flex-1">
            <Search aria-hidden="true" className="pointer-events-none absolute right-3 top-1/2 size-3.5 -translate-y-1/2 text-text-secondary" />
            <Input type="search" aria-label={t("settings.resources.search")} placeholder={t("settings.resources.search")} value={query} onChange={(event) => setQuery(event.target.value)}
              className="h-10 bg-elevated-bg pr-9 text-sm" />
          </div>
        </div>

        <div className="preference-card resource-list" data-app-surface="card" aria-busy={loading}>
          {visibleRuntimes.length === 0 && (
            <div role="status" className="py-8 text-center text-[13px] text-text-secondary">
              {unverified && filter !== "all" ? (loading ? t("settings.resources.empty.checking") : t("settings.resources.empty.unverified")) :
                loading && runtimes.length === 0 ? t("settings.resources.empty.loading") : needle ? t("settings.resources.empty.noMatch") : t("settings.resources.empty.none")}
            </div>
          )}
          {groups.map((group) => {
            const entries = visibleRuntimes.filter((family) => resourceVisual(family.selected)[0] === group);
            if (!entries.length) return null;
            return (
              <section key={group} aria-label={groupLabel(group)}>
                <h3 className="sr-only">{groupLabel(group)}</h3>
                <ItemGroup className="divide-y divide-border-theme">
                  {entries.map((family) => {
                    const runtime = family.selected;
                    const [, logo] = resourceVisual(runtime);
                    const installing = installingIds.has(runtime.id);
                    const unavailable = unavailableReason(runtime);
                    const failed = !runtime.installed && failedIds.has(runtime.id);
                    const needsMaintenance = runtime.installed && (runtime.maintenance === "update" || runtime.maintenance === "different" || runtime.maintenance === "repair");
                    const percent = runtimeProgressPercent(progress[runtime.id]);
                    const cancelling = cancellingIds.has(runtime.id);
                    const committing = committingIds.has(runtime.id);
                    const canUninstall = runtime.installed && runtime.install_source !== "system" && runtime.install_source !== "fallback";
                    return (
                      <Item key={family.key} size="sm" className="min-h-[72px] flex-wrap gap-x-3.5 gap-y-2 rounded-none border-0 px-0">
                        <ItemMedia aria-hidden="true" className="size-10 rounded-[14px] bg-hover-bg p-2">
                          {logo ? <img alt="" src={logo} draggable={false} className="size-full object-contain" /> : <Package className="size-5 text-slate-600" />}
                        </ItemMedia>
                        <ItemContent className="min-w-0 flex-1 basis-32 gap-0.5">
                          <ItemTitle className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[15px] font-medium text-text-base">
                            <span className="min-w-0 break-words">{resourceName(runtime)}</span>
                            {family.system && <span className="rounded-full bg-emerald-500/10 px-2 text-[11px] font-medium text-emerald-700 dark:text-emerald-400">{t("settings.resources.status.systemAvailable")}</span>}
                            {family.system && !family.managed && <span className="rounded-full bg-emerald-500/10 px-2 text-[11px] font-medium text-emerald-700 dark:text-emerald-400">{t("settings.resources.status.systemInstalled")}</span>}
                            {family.managed && <span className={`rounded-full px-2 text-[11px] font-medium ${needsMaintenance ? "bg-amber-500/10 text-amber-700 dark:text-amber-400" : "bg-emerald-500/10 text-emerald-700 dark:text-emerald-400"}`}>{needsMaintenance ? t("settings.resources.status.newVersion") : t("settings.resources.status.managedInstalled")}</span>}
                            {runtime.is_default && <span className="rounded-full bg-blue-500/10 px-2 text-[11px] font-medium text-blue-700 dark:text-blue-400">{t("settings.resources.status.defaultVersion")}</span>}
                            {failed && <span className="rounded-full bg-red-500/10 px-2 text-[11px] font-medium text-red-600 dark:text-red-400">{t("settings.resources.status.installFailed")}</span>}
                          </ItemTitle>
                          <ItemDescription className="flex flex-wrap items-center gap-x-2 gap-y-1 tabular-nums">
                            {family.system && <span>{t("settings.resources.version.system", { version: family.system.system_version ?? family.system.version })}</span>}
                            {family.managed && <span>{t("settings.resources.version.managed", { version: family.managed.version })}</span>}
                            {family.variants.length > 1 ? (
                              <DropdownMenu>
                                <DropdownMenuTrigger asChild>
                                  <Button variant="ghost" size="sm" className="h-6 gap-1 px-1.5 text-[12px] font-medium hover:bg-hover-bg">
                                    {t("settings.resources.version.download", { version: runtime.version })}
                                  </Button>
                                </DropdownMenuTrigger>
                                <DropdownMenuContent align="start" className="min-w-56">
                              {family.variants.map((variant, index) => (
                                    <DropdownMenuItem key={variant.id} onSelect={() => {
                                      if (filter === "installed" && !managedInstalled(variant)) setFilter("all");
                                      setSelectedIds(current => ({ ...current, [family.key]: variant.id }));
                                    }}>
                                      <span className="w-4">{variant.id === runtime.id && <Check className="size-3.5" />}</span>
                                      <span className="flex-1 tabular-nums">{variant.version}</span>
                                      {variant.is_default && <span className="rounded bg-blue-500/10 px-1.5 py-0.5 text-[10px] text-blue-700 dark:text-blue-400">{t("settings.resources.status.default")}</span>}
                                      {index === 0 && !variant.is_default && <span className="rounded bg-hover-bg px-1.5 py-0.5 text-[10px] text-text-secondary">{t("settings.resources.status.recommended")}</span>}
                                      <span className="text-[11px] text-text-secondary">{formatBytes(variant.size_bytes, t("settings.resources.summary.unknownSize"))}</span>
                                    </DropdownMenuItem>
                                  ))}
                                </DropdownMenuContent>
                              </DropdownMenu>
                            ) : <span>{runtime.version}</span>}
                            <span>{formatBytes(runtime.size_bytes, t("settings.resources.summary.unknownSize"))}</span>
                          </ItemDescription>
                        </ItemContent>
                        <ItemActions className="ml-auto flex-wrap gap-3">
                            {runtime.installed && <span className={`rounded-full px-2 text-[11px] font-medium ${runtime.maintenance === "update" || runtime.maintenance === "different" ? "bg-blue-500/10 text-blue-700 dark:text-blue-400" : needsMaintenance ? "bg-amber-500/10 text-amber-700 dark:text-amber-400" : "bg-emerald-500/10 text-emerald-700 dark:text-emerald-400"}`}>{runtime.maintenance === "update" || runtime.maintenance === "different" ? t("settings.resources.status.newVersion") : needsMaintenance ? t("settings.resources.status.needsRepair") : t("settings.resources.status.installed")}</span>}

                          {installing ? (
                            <div className="flex items-center gap-2">
                              <Progress className="h-1 w-[100px] bg-hover-bg [&>div]:bg-[var(--theme-accent)]"
                                value={percent} aria-label={resourceName(runtime)} />
                              <span className="text-[13px] tabular-nums text-text-secondary">
                                {cancelling ? t("settings.resources.progress.cancelling") : committing ? t("settings.resources.progress.installing") : percent === null ? "…" : `${percent}%`}
                              </span>
                              <Tooltip>
                                <TooltipTrigger render={
                                  <Button size="icon" variant="ghost" className="size-7 text-text-secondary"
                                    aria-label={cancelling ? t("settings.resources.progress.cancelingAria", { name: resourceName(runtime) }) : committing ? t("settings.resources.progress.installingAria", { name: resourceName(runtime) }) : t("settings.resources.progress.cancelDownloadAria", { name: resourceName(runtime), percent: percent === null ? "" : t("settings.resources.progress.downloaded", { percent }) })}
                                    disabled={cancelling || committing} onClick={() => cancelRuntime(runtime)} />
                                }><X aria-hidden size={16}/></TooltipTrigger>
                                <TooltipContent>{t("settings.resources.actions.cancelDownload")}</TooltipContent>
                              </Tooltip>
                            </div>
                          ) : unverified ? (
                            <span className="text-xs text-text-secondary">{loading ? t("settings.resources.empty.checking") : t("settings.resources.empty.unverified")}</span>
                          ) : family.managed ? (
                            <>
                              {needsMaintenance && runtime.install_source === "active" && (
                                <Button size="sm" variant="outline" className={outlineButton} onClick={() => void installRuntime(runtime)}>
                                  {runtime.maintenance === "repair" ? t("settings.resources.actions.repair") : t("settings.resources.actions.update")}
                                </Button>
                              )}
                              {runtime.install_path && (
                                <Button size="sm" variant="ghost" className="preference-action" onClick={() => revealRuntime(runtime)}>
                                  <FolderOpen aria-hidden="true" className="size-3.5" />{t("settings.resources.actions.reveal")}
                                </Button>
                              )}
                              {(canUninstall || ["node", "python", "java"].includes(runtime.capability)) && (
                                <DropdownMenu>
                                  <DropdownMenuTrigger asChild>
                                    <Button size="icon" variant="ghost" className="size-8 hover:bg-hover-bg" aria-label={t("settings.resources.actions.more", { name: resourceName(runtime) })}>
                                      <Ellipsis aria-hidden="true" className="size-4" />
                                    </Button>
                                  </DropdownMenuTrigger>
                                  <DropdownMenuContent align="end">
                                    {canUninstall && <DropdownMenuItem className="text-red-600 data-[highlighted]:bg-hover-bg dark:text-red-400" onSelect={() => setUninstallTarget(runtime)}>{t("settings.resources.actions.uninstallMore")}</DropdownMenuItem>}
                                    {["node", "python", "java"].includes(runtime.capability) && !runtime.is_default && (
                                      <DropdownMenuItem onSelect={() => void setDefaultRuntime(runtime)}>{t("settings.resources.actions.setDefault")}</DropdownMenuItem>
                                    )}
                                  </DropdownMenuContent>
                                </DropdownMenu>
                              )}
                            </>
                          ) : unavailable ? (
                            <Tooltip>
                              <TooltipTrigger render={<span tabIndex={0} aria-label={t("settings.resources.status.unavailableAria", { reason: t("settings.resources.status.unavailable") })} />} className="inline-flex">
                                <Button size="sm" variant="outline" className={outlineButton} disabled>{t("settings.resources.status.unavailable")}</Button>
                              </TooltipTrigger>
                              <TooltipContent>{t("settings.resources.status.unavailableAria", { reason: t("settings.resources.status.unavailable") })}</TooltipContent>
                            </Tooltip>
                          ) : (
                            <Button size="sm" variant="outline" className={outlineButton} onClick={() => installRuntime(runtime)}>{failed ? t("settings.resources.actions.retry") : t("settings.resources.actions.download")}</Button>
                          )}
                        </ItemActions>
                      </Item>
                    );
                  })}
                </ItemGroup>
              </section>
            );
          })}
        </div>
      </div>

      <Dialog open={uninstallTarget !== null} onOpenChange={(open) => { if (!open && !uninstalling) setUninstallTarget(null); }}>
        <DialogContent className="max-w-sm" aria-labelledby="resource-uninstall-title" aria-describedby="resource-uninstall-description" closeOnBackdrop={!uninstalling} closeOnEscape={!uninstalling}>
          <DialogHeader><DialogTitle id="resource-uninstall-title">{t("settings.resources.dialog.uninstallTitle", { name: uninstallTarget ? resourceName(uninstallTarget) : "" })}</DialogTitle></DialogHeader>
          <DialogDescription id="resource-uninstall-description" className="px-6">{t("settings.resources.dialog.uninstallDescription")}</DialogDescription>
          <DialogFooter>
            <Button autoFocus variant="outline" className={outlineButton} disabled={uninstalling} onClick={() => setUninstallTarget(null)}>{t("settings.resources.actions.cancel")}</Button>
            <Button variant="destructive" disabled={uninstalling || !uninstallTarget} onClick={() => { if (uninstallTarget) void uninstallRuntime(uninstallTarget); }}>
              {uninstalling ? t("settings.resources.progress.uninstalling") : t("settings.resources.actions.uninstall")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </TooltipProvider>
  );
}
