import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useListBatch } from "./ui/ListBatch";
import type { ReactNode } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Anchor,
  ArrowLeft,
  CircleAlert,
  CircleCheck,
  Ellipsis,
  FileArchive,
  FileText,
  FolderOpen,
  KeyRound,
  Mic,
  Monitor,
  MousePointer2,
  Pen,
  Plug,
  Plus,
  Puzzle,
  RefreshCw,
  TriangleAlert,
  WandSparkles,
  X,
  type LucideIcon,
} from "lucide-react";
import {
  createPlugin,
  initializePluginDependencies,
  installPluginFromDir,
  installPluginFromZip,
  isTauri,
  listPluginOutputStyles,
  listPlugins,
  readPlugin,
  scanPlugin,
  scanPluginZip,
  setPluginEnabled,
  uninstallPlugin,
} from "../api";
import type {
  CreatePluginDraft,
  Plugin,
  PluginContributionEntry,
  PluginDiagnosticSeverity,
  PluginOutputStyle,
  PluginScanReport,
  PluginSummary,
} from "../types";
import { Button } from "./shadcn/button";
import { CustomizeHeading, CustomizeItem, CustomizePage, toolbarIconBtn } from "./CustomizePage";
import layout from "./CustomizePage.module.css";
import { HoverInfo } from "./ui/HoverInfo";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "./shadcn/dropdown-menu";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./shadcn/dialog";
import { Input } from "./shadcn/input";
import { Label } from "./shadcn/label";
import { Switch } from "./shadcn/arc/switch";
import { Textarea } from "./shadcn/textarea";

type OriginFilter = "all" | "builtin" | "workspace" | "personal";

type PendingScanAction = {
  title: string;
  submitLabel: string;
  report: PluginScanReport;
  authenticationHint?: string | null;
  onConfirm: () => Promise<void>;
  onCancel?: () => Promise<void>;
};

type PendingConfirmAction = {
  title: string;
  message: string;
  submitLabel: string;
  tone?: "danger" | "warning";
  dependents?: PluginSummary["required_by"];
  onConfirm: () => Promise<void>;
};

const originTabKeys: Array<{ id: OriginFilter; key: string }> = [
  { id: "all", key: "plugins.originTabs.all" },
  { id: "builtin", key: "plugins.originTabs.builtin" },
  { id: "workspace", key: "plugins.originTabs.workspace" },
  { id: "personal", key: "plugins.originTabs.personal" },
];

const categoryOrder = [
  "Featured",
  "Productivity",
  "Developer Tools",
  "Data & Analytics",
  "Creativity",
  "Security",
];

const emptyCreateDraft: CreatePluginDraft = {
  name: "",
  description: "",
  directory: "",
  category: "Developer Tools",
};

export function PluginsView({ onOpenSettingsPage }: { onOpenSettingsPage?: (pluginId: string, pageId: string) => void } = {}) {
  const { t } = useTranslation();
  const originTabs = originTabKeys.map(tab => ({ id: tab.id, label: t(tab.key) }));
  const [plugins, setPlugins] = useState<PluginSummary[]>([]);
  const [selectedPlugin, setSelectedPlugin] = useState<Plugin | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [outputStyles, setOutputStyles] = useState<PluginOutputStyle[]>([]);
  const [query, setQuery] = useState("");
  const [origin, setOrigin] = useState<OriginFilter>("all");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [createOpen, setCreateOpen] = useState(false);
  const [createDraft, setCreateDraft] = useState<CreatePluginDraft>(emptyCreateDraft);
  const [scanDialog, setScanDialog] = useState<PendingScanAction | null>(null);
  const [scanBusy, setScanBusy] = useState(false);
  const [confirmDialog, setConfirmDialog] = useState<PendingConfirmAction | null>(null);
  const [confirmBusy, setConfirmBusy] = useState(false);

  const load = async () => {
    setLoading(true);
    setError(null);
    try {
      const pluginRows = await listPlugins();
      setPlugins(pluginRows);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    const unlisten = listen("deepagent:plugins-changed", () => {
      void listPlugins().then((rows) => { if (!disposed) setPlugins(rows); })
        .catch((error) => { if (!disposed) setError(String(error)); });
      if (selectedId) void readPlugin(selectedId)
        .then((plugin) => { if (!disposed) setSelectedPlugin(plugin); })
        .catch((error) => { if (!disposed) setError(String(error)); });
    });
    return () => { disposed = true; void unlisten.then((stop) => stop()); };
  }, [selectedId]);

  useEffect(() => {
    if (!selectedId) {
      setSelectedPlugin(null);
      setOutputStyles([]);
      return;
    }
    let cancelled = false;
    setError(null);
    setSelectedPlugin(null);
    setOutputStyles([]);
    setDetailLoading(true);
    void readPlugin(selectedId)
      .then((plugin) => {
        if (cancelled) return;
        setSelectedPlugin(plugin);
        setDetailLoading(false);
        if (!plugin) setError(t("plugins.notFoundWithId", {id: selectedId}));
        if (!plugin) return;
        void listPluginOutputStyles()
          .then((styles) => {
            if (!cancelled) setOutputStyles(styles);
          })
          .catch((err) => {
            if (!cancelled) setError(t("plugins.stylesLoadFailed", {error: err instanceof Error ? err.message : String(err)}));
          });
      })
      .catch((err) => {
        if (cancelled) return;
        setError(err instanceof Error ? err.message : String(err));
        setDetailLoading(false);
      });
    return () => { cancelled = true; };
  }, [selectedId]);

  const selected = selectedPlugin?.id === selectedId ? selectedPlugin : null;
  const selectedOutputStyles = selected
    ? outputStyles.filter((style) => style.plugin_id === selected.id)
    : [];

  const installed = useMemo(
    () => plugins.filter((plugin) => plugin.installed || plugin.enabled),
    [plugins],
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return plugins.filter((plugin) => {
      const text = [
        plugin.id,
        plugin.name,
        plugin.display_name,
        plugin.description,
        plugin.developer,
        plugin.category,
        plugin.keywords.join(" "),
        plugin.capabilities.join(" "),
      ]
        .filter(Boolean)
        .join(" ")
        .toLowerCase();
      return (
        (!q || text.includes(q)) &&
        (origin === "all" || plugin.origin === origin)
      );
    });
  }, [origin, plugins, query]);

  const installedBatch = useListBatch(installed);
  const ordered = useMemo(() => {
    const rank = (category: string) => {
      const index = categoryOrder.indexOf(category || "Developer Tools");
      return index < 0 ? categoryOrder.length : index;
    };
    return [...filtered].sort((a, b) => rank(a.category ?? "") - rank(b.category ?? ""));
  }, [filtered]);
  const catalog = useListBatch(ordered, JSON.stringify([origin, query]));
  const grouped = useMemo(() => {
    const known = new Set(categoryOrder);
    const groups = categoryOrder.map((category) => ({
      category,
      plugins: catalog.rows.filter(
        (plugin) => (plugin.category || "Developer Tools") === category,
      ),
    }));
    const other = catalog.rows.filter((plugin) => !known.has(plugin.category || "Developer Tools"));
    if (other.length > 0) groups.push({ category: "Other", plugins: other });
    return groups.filter((group) => group.plugins.length > 0);
  }, [catalog.rows]);

  const applyPluginToggle = async (plugin: PluginSummary | Plugin, enabled: boolean) => {
    setBusyId(plugin.id);
    setError(null);
    try {
      const updated = await setPluginEnabled(plugin.id, enabled);
      setSelectedPlugin((current) => current?.id === updated.id ? updated : current);
      setPlugins(await listPlugins());
      if (selectedId === plugin.id) {
        setOutputStyles(await listPluginOutputStyles());
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  };

  const togglePlugin = async (plugin: PluginSummary | Plugin, enabled: boolean) => {
    if (!enabled && plugin.enabled && plugin.required_by.length > 0) {
      setConfirmDialog({
        title: t("plugins.confirm.disableTitle", {name: plugin.display_name}),
        message: t("plugins.confirm.disableMessage"),
        submitLabel: t("plugins.confirm.disable"),
        tone: "warning",
        dependents: plugin.required_by,
        onConfirm: async () => applyPluginToggle(plugin, false),
      });
      return;
    }
    await applyPluginToggle(plugin, enabled);
  };

  const removePlugin = async (plugin: PluginSummary | Plugin) => {
    if (plugin.origin === "builtin" || plugin.origin === "workspace") {
      await togglePlugin(plugin, false);
      return;
    }
    setConfirmDialog({
      title: t("plugins.confirm.uninstallTitle", {name: plugin.display_name}),
      message:
        plugin.required_by.length > 0
          ? t("plugins.confirm.uninstallMessage")
          : t("plugins.confirm.uninstallQuestion"),
      submitLabel: t("plugins.confirm.uninstall"),
      tone: "danger",
      dependents: plugin.required_by,
      onConfirm: async () => {
        setBusyId(plugin.id);
        setError(null);
        try {
          await uninstallPlugin(plugin.id, false);
          await load();
          setSelectedId(null);
        } catch (err) {
          setError(err instanceof Error ? err.message : String(err));
        } finally {
          setBusyId(null);
        }
      },
    });
  };

  const chooseDirectory = async (): Promise<string | null> => {
    if (isTauri()) {
      const dialog = await import("@tauri-apps/plugin-dialog");
      const selected = await dialog.open({
        title: t("plugins.chooseDirectory"),
        directory: true,
        multiple: false,
      });
      return typeof selected === "string" ? selected : null;
    }
    return window.prompt(t("plugins.directoryPath"))?.trim() || null;
  };

  const chooseZip = async (): Promise<string | null> => {
    if (isTauri()) {
      const dialog = await import("@tauri-apps/plugin-dialog");
      const selected = await dialog.open({
        title: t("plugins.chooseZip"),
        multiple: false,
        filters: [{ name: "Zip", extensions: ["zip"] }],
      });
      return typeof selected === "string" ? selected : null;
    }
    return window.prompt(t("plugins.zipPath"))?.trim() || null;
  };

  const openScanDialog = (action: PendingScanAction) => {
    setScanDialog(action);
  };

  const confirmScanDialog = async () => {
    if (!scanDialog || scanDialog.report.errors.length > 0) return;
    setScanBusy(true);
    setError(null);
    try {
      await scanDialog.onConfirm();
      setScanDialog(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setScanBusy(false);
    }
  };

  const closeScanDialog = async () => {
    if (!scanDialog || scanBusy) return;
    const action = scanDialog;
    setScanDialog(null);
    if (action.onCancel) {
      try {
        await action.onCancel();
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      }
    }
  };

  const confirmActionDialog = async () => {
    if (!confirmDialog) return;
    setConfirmBusy(true);
    setError(null);
    try {
      await confirmDialog.onConfirm();
      setConfirmDialog(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setConfirmBusy(false);
    }
  };

  const prepareDependencies = async (plugin: Plugin) => {
    setBusyId(plugin.id);
    setError(null);
    try {
      await initializePluginDependencies(plugin.id, plugin.origin === "personal");
      const updated = await readPlugin(plugin.id);
      setSelectedPlugin(current => current?.id === plugin.id ? updated : current);
      setPlugins(await listPlugins());
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusyId(null);
    }
  };

  const finishInstall = async (plugin: Plugin) => {
    await load();
    setSelectedId(plugin.id);
    if (plugin.dependencies_pending) await prepareDependencies(plugin);
  };

  const installFromDirectory = async () => {
    const path = await chooseDirectory();
    if (!path) return;
    setLoading(true);
    setError(null);
    try {
      const report = await scanPlugin(path);
      openScanDialog({
        title: t("plugins.installDirectory"),
        submitLabel: highRiskCount(report) > 0 ? t("plugins.continueInstall") : t("plugins.install"),
        report,
        onConfirm: async () => {
          const plugin = await installPluginFromDir(path, true);
          await finishInstall(plugin);
        },
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  const installFromArchive = async () => {
    const path = await chooseZip();
    if (!path) return;
    setLoading(true);
    setError(null);
    try {
      const report = await scanPluginZip(path);
      openScanDialog({
        title: t("plugins.installZip"),
        submitLabel: highRiskCount(report) > 0 ? t("plugins.continueInstall") : t("plugins.install"),
        report,
        onConfirm: async () => {
          const plugin = await installPluginFromZip(path, true);
          await finishInstall(plugin);
        },
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoading(false);
    }
  };

  const submitCreate = async () => {
    if (!createDraft.name?.trim()) return;
    setError(null);
    try {
      const plugin = await createPlugin(createDraft);
      setCreateOpen(false);
      setCreateDraft(emptyCreateDraft);
      await load();
      setSelectedId(plugin.id);
      setOrigin("personal");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div data-app-surface="workspace" className="plugins-view h-full w-full min-w-0 overflow-hidden bg-transparent">
      {selectedId ? (
        selected ? (
          <PluginDetail
            plugin={selected}
            outputStyles={selectedOutputStyles}
            error={error}
            busy={busyId === selected.id}
            onBack={() => setSelectedId(null)}
            onToggle={(enabled) => togglePlugin(selected, enabled)}
            onRepair={() => void prepareDependencies(selected)}
            onOpenSettingsPage={onOpenSettingsPage}
          />
        ) : (
          <div className="mx-auto w-full max-w-[984px] px-6 py-[26px]">
            <Button variant="ghost" onClick={() => setSelectedId(null)}>{t("plugins.backToList")}</Button>
            <EmptyState text={detailLoading ? t("plugins.loadingDetails") : error || t("plugins.notFound")} />
          </div>
        )
      ) : (
        <CustomizePage<OriginFilter> title={t("plugins.title")} tabs={originTabs} active={origin} onSelect={setOrigin}
          search={query} onSearch={setQuery} placeholder={t("plugins.searchPlaceholder")}
          actions={<>
            <HoverInfo content={t("plugins.refresh")}>
              <Button variant="ghost" size="icon" className={toolbarIconBtn} aria-label={t("plugins.refresh")} onClick={() => void load()}>
                <RefreshCw className={loading ? "size-4 animate-spin" : "size-4"} />
              </Button>
            </HoverInfo>
            <DropdownMenu>
              <HoverInfo content={t("plugins.addPlugin")}>
                <DropdownMenuTrigger asChild>
                  <Button variant="ghost" size="icon" className={toolbarIconBtn} aria-label={t("plugins.addPlugin")}>
                    <Plus className="size-4" />
                  </Button>
                </DropdownMenuTrigger>
              </HoverInfo>
              <DropdownMenuContent align="end" className="w-44 space-y-0.5 rounded-[18px] p-2">
                <DropdownMenuItem className="h-9 gap-2.5 rounded-xl px-2.5" onSelect={() => void installFromDirectory()}><FolderOpen className="size-4" />{t("plugins.directoryInstall")}</DropdownMenuItem>
                <DropdownMenuItem className="h-9 gap-2.5 rounded-xl px-2.5" onSelect={() => void installFromArchive()}><FileArchive className="size-4" />{t("plugins.zipInstall")}</DropdownMenuItem>
                <DropdownMenuItem className="h-9 gap-2.5 rounded-xl px-2.5" onSelect={() => setCreateOpen(true)}><Plus className="size-4" />{t("plugins.create")}</DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </>}>

            {error && (
              <div className="mb-5 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-[13px] text-red-700">
                {error}
              </div>
            )}

            <section className="mb-[22px]">
              <CustomizeHeading>{t("plugins.installedCount", {count: installed.length})}</CustomizeHeading>
              {installed.length === 0 ? (
                <EmptyState text={t("plugins.noInstalled")} />
              ) : (
                <div className={`plugin-list-grid ${layout.grid}`}>
                  {installedBatch.rows.map((plugin) => (
                    <PluginRow
                      key={plugin.id}
                      plugin={plugin}
                      busy={busyId === plugin.id}
                      onOpen={() => setSelectedId(plugin.id)}
                      onToggle={(enabled) => togglePlugin(plugin, enabled)}
                      onRemove={() => removePlugin(plugin)}
                    />
                  ))}
                </div>
              )}
              {installedBatch.more}
            </section>

            {loading ? (
              <EmptyState text={t("plugins.loading")} />
            ) : grouped.length === 0 ? (
              <EmptyState text={t("plugins.noMatch")} />
            ) : (
              grouped.map((group) => (
                <section key={group.category} className="mb-[22px]">
                  <CustomizeHeading>{categoryLabel(group.category, t)}</CustomizeHeading>
                  <div className={`plugin-list-grid ${layout.grid}`}>
                    {group.plugins.map((plugin) => (
                      <PluginRow
                        key={plugin.id}
                        plugin={plugin}
                        busy={busyId === plugin.id}
                        onOpen={() => setSelectedId(plugin.id)}
                        onToggle={(enabled) => togglePlugin(plugin, enabled)}
                        onRemove={() => removePlugin(plugin)}
                      />
                    ))}
                  </div>
                </section>
              ))
            )}
            {catalog.more}

        </CustomizePage>
      )}

      {createOpen && (
        <CreateDialog
          draft={createDraft}
          onChange={setCreateDraft}
          onClose={() => setCreateOpen(false)}
          onSubmit={submitCreate}
        />
      )}
      {scanDialog && (
        <PluginScanDialog
          action={scanDialog}
          busy={scanBusy}
          onClose={closeScanDialog}
          onConfirm={confirmScanDialog}
        />
      )}
      {confirmDialog && (
        <ConfirmDialog
          action={confirmDialog}
          busy={confirmBusy}
          onClose={() => {
            if (!confirmBusy) setConfirmDialog(null);
          }}
          onConfirm={confirmActionDialog}
        />
      )}
    </div>
  );
}

function PluginRow({
  plugin,
  busy,
  onOpen,
  onToggle,
  onRemove,
}: {
  plugin: PluginSummary;
  busy: boolean;
  onOpen: () => void;
  onToggle: (enabled: boolean) => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex min-h-[71px] min-w-0 items-center gap-2 rounded-[14px] pr-3 transition-colors hover:bg-ui-tint">
      <Button
        type="button"
        onClick={onOpen}
        variant="ghost"
        className="h-auto min-w-0 flex-1 justify-start gap-3 rounded-[14px] p-3 text-left hover:bg-transparent"
      >
        <CustomizeItem icon={<PluginIcon plugin={plugin} />} name={plugin.display_name}
          description={plugin.description}
          badge={<HoverInfo content={plugin.capabilities.join(" · ")}><span>{plugin.available ? originLabel(plugin.origin, t) : t("plugins.unavailable")}</span></HoverInfo>} />
      </Button>
      <Switch
        checked={plugin.enabled}
        onCheckedChange={onToggle}
        disabled={busy || !plugin.available}
        aria-label={`${plugin.enabled ? t("plugins.disable") : t("plugins.enable")} ${plugin.display_name}`}
      />
      {plugin.origin === "personal" && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("plugins.pluginOptions", {name: plugin.display_name})}
              title={t("plugins.pluginOptionsTitle")}
            >
              <Ellipsis className="h-4 w-4" aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem className="text-red-600" onSelect={onRemove}>
              {t("plugins.uninstall")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </div>
  );
}

function PluginDetail({
  plugin,
  outputStyles,
  error,
  busy,
  onBack,
  onToggle,
  onRepair,
  onOpenSettingsPage,
}: {
  plugin: Plugin;
  outputStyles: PluginOutputStyle[];
  error: string | null;
  busy: boolean;
  onBack: () => void;
  onToggle: (enabled: boolean) => void;
  onRepair: () => void;
  onOpenSettingsPage?: (pluginId: string, pageId: string) => void;
}) {
  const { t } = useTranslation();
  const settingsPages = (plugin.contributions ?? []).filter(
    (contribution): contribution is Extract<PluginContributionEntry, { kind: "page" }> =>
      contribution.kind === "page"
        && contribution.placement === "settings"
        && contribution.entry.kind === "host_component",
  );

  return (
    <div className="h-full overflow-y-auto custom-scrollbar">
      <div className="mx-auto w-full max-w-[984px] px-6 py-[26px]">
        <Button
          onClick={onBack}
          variant="ghost"
          size="sm"
          className="mb-6 h-5 gap-2 px-0 py-0 text-sm hover:bg-transparent"
        >
          <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" />
          {t("plugins.pluginList")}
        </Button>

        {error && (
          <div className="mb-5 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-[13px] text-red-700">
            {error}
          </div>
        )}

        <div className="mb-6 flex flex-wrap items-center justify-between gap-5">
          <div className="flex min-w-0 items-center gap-4">
            <PluginIcon plugin={plugin} size="lg" />
            <div className="min-w-0">
              <div className="mb-2 flex items-center gap-2">
                <h1 className="truncate text-[26px] font-bold leading-[37px] text-text-base">
                  {plugin.display_name}
                </h1>
                <StatusBadge plugin={plugin} />
              </div>
              <p className="text-[14px] text-text-secondary">{plugin.description}</p>
              <PluginStateBadges plugin={plugin} />
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {plugin.dependencies_pending && (
              <Button variant="outline" disabled={busy} onClick={onRepair}>
                {busy ? t("plugins.installingDependencies") : t("plugins.repairDependencies")}
              </Button>
            )}
            {plugin.enabled && onOpenSettingsPage && settingsPages.map(contribution => (
              <Button
                key={contribution.id}
                variant="outline"
                onClick={() => onOpenSettingsPage(plugin.id, contribution.id)}
              >
                {contribution.title}
              </Button>
            ))}
              <Switch
              checked={plugin.enabled}
              onCheckedChange={onToggle}
              disabled={busy || !plugin.available}
              aria-label={t("plugins.pluginToggle", {name: plugin.display_name})}
            />
          </div>
        </div>

        <p className="mb-6 max-w-[760px] text-[13px] leading-[18px] text-text-secondary">
          {plugin.long_description || plugin.description}
        </p>

        <div className="mb-6 grid grid-cols-[repeat(auto-fit,minmax(min(128px,100%),1fr))] gap-2.5">
          <Metric label={t("plugins.metrics.skills")} value={plugin.skill_count} />
          <Metric label={t("plugins.metrics.mcp")} value={plugin.mcp_server_count} />
          <Metric label={t("plugins.metrics.hooks")} value={plugin.hook_count} />
          <Metric label={t("plugins.metrics.commands")} value={plugin.command_count} />
          <Metric label={t("plugins.metrics.apps")} value={plugin.app_count} />
          <Metric label={t("plugins.metrics.styles")} value={plugin.output_style_count ?? 0} />
        </div>

        {(plugin.contributions?.length ?? 0) > 0 && <ContributionsSection contributions={plugin.contributions ?? []} />}
        <InfoSection plugin={plugin} />
        {outputStyles.length > 0 && (
          <OutputStylesSection styles={outputStyles} />
        )}
        {plugin.required_by.length > 0 && <DependentsSection plugin={plugin} />}
        {plugin.errors.length > 0 && <ErrorSection plugin={plugin} />}
      </div>
    </div>
  );
}

function ContributionsSection({ contributions }: { contributions: PluginContributionEntry[] }) {
  const { t } = useTranslation();
  return (
    <section className="mb-[22px]">
      <h2 className="mb-4 text-[16px] font-semibold text-text-base">{t("plugins.capabilitiesProvided")}</h2>
      <div className="flex flex-wrap gap-2">
        {contributions.map((contribution) => {
          return (
            <span
              key={`${contribution.kind}:${contribution.id}`}
              className="inline-flex items-center gap-2 rounded-full border border-border-theme px-3 py-1.5 text-[12px] text-text-base"
            >
              <span className="font-medium">{contributionTitle(contribution)}</span>
              <MiniBadge>{contributionKindLabel(contribution.kind, t)}</MiniBadge>
            </span>
          );
        })}
      </div>
    </section>
  );
}

function contributionTitle(contribution: PluginContributionEntry): string {
  if (contribution.kind === "page" || contribution.kind === "download_resource") {
    return contribution.title;
  }
  return contribution.id;
}

function contributionKindLabel(kind: PluginContributionEntry["kind"], translate: (key: string) => string): string {
  switch (kind) {
    case "host_tool": return translate("plugins.contributionKinds.tool");
    case "page": return translate("plugins.contributionKinds.page");
    case "download_resource": return translate("plugins.contributionKinds.download");
  }
}

function InfoSection({ plugin }: { plugin: Plugin }) {
  const { t } = useTranslation();
  return (
    <section className="mb-[22px]">
      <h2 className="mb-6 text-[17px] font-bold leading-6 text-text-base">{t("plugins.info")}</h2>
      <div className="grid auto-rows-[minmax(36px,auto)] grid-cols-[min(158px,33%)_1fr] items-center gap-x-3 text-[13px]">
        <Info label="ID" value={plugin.id} mono />
        <Info label={t("plugins.infoFields.origin")} value={originLabel(plugin.origin, t)} />
        <Info label={t("plugins.infoFields.dialect")} value={plugin.dialect || "-"} />
        <Info label={t("plugins.infoFields.developer")} value={plugin.developer || "-"} />
        <Info label={t("plugins.infoFields.version")} value={plugin.version || "-"} />
        <Info label={t("plugins.infoFields.category")} value={categoryLabel(plugin.category || "Other", t)} />
        <Info label={t("plugins.infoFields.state")} value={pluginStateLabel(plugin.state, t)} />
        <Info label={t("plugins.infoFields.health")} value={pluginHealthLabel(plugin.health_status, t)} />
        <Info label={t("plugins.infoFields.execution")} value={pluginExecutionLabel(plugin.execution_kind, t)} />
        <Info label={t("plugins.infoFields.license")} value={pluginLicenseLabel(plugin.license_status, t)} />
        <Info label={t("plugins.infoFields.runtimeRequired")} value={plugin.runtime_required ? t("plugins.yes") : t("plugins.no")} />
        <Info label={t("plugins.infoFields.runtimeAvailable")} value={plugin.runtime_available ? t("plugins.available") : t("plugins.unavailable")} />
        <Info label={t("plugins.infoFields.entrypoints")} value={plugin.entrypoints.join(", ") || "-"} />
        <Info label={t("plugins.infoFields.runtimePayload")} value={plugin.has_runtime_payload ? t("plugins.yes") : t("plugins.no")} />
        <Info label={t("plugins.infoFields.lastHealthCheck")} value={plugin.last_health_check || "-"} />
        <Info label={t("plugins.infoFields.healthError")} value={plugin.health_error || "-"} />
        <Info label={t("plugins.infoFields.capabilities")} value={plugin.capabilities.join(", ") || "-"} />
        <Info label={t("plugins.infoFields.permissions")} value={plugin.permissions.join(", ") || "-"} />
        <Info label={t("plugins.infoFields.path")} value={plugin.path || "-"} mono />
        <Info label={t("plugins.infoFields.dataDir")} value={plugin.data_dir || "-"} mono />
        <Info label="Manifest" value={plugin.manifest_path || "-"} mono />
        {plugin.overridden_by && <Info label={t("plugins.infoFields.overriddenBy")} value={plugin.overridden_by} mono />}
      </div>
    </section>
  );
}

// Agent Plugins §11.3 separates findings that make a plugin unusable from those
// that only skip one component. Rendering both identically overstates the
// second, so severity drives the styling and the section title.
const severityStyles: Record<
  PluginDiagnosticSeverity,
  { container: string; label: string }
> = {
  error: {
    container: "border-red-200 bg-red-50 text-red-800",
    label: "plugins.severity.error",
  },
  warning: {
    container: "border-amber-200 bg-amber-50 text-amber-800",
    label: "plugins.severity.skipped",
  },
  info: {
    container: "border-border-theme bg-ui-tint text-text-secondary",
    label: "plugins.severity.info",
  },
};

/** Missing severity means the payload predates the field; assume the worst. */
function severityOf(error: Plugin["errors"][number]): PluginDiagnosticSeverity {
  return error.severity ?? "error";
}

function ErrorSection({ plugin }: { plugin: Plugin }) {
  const { t } = useTranslation();
  const order: PluginDiagnosticSeverity[] = ["error", "warning", "info"];
  const sorted = [...plugin.errors].sort(
    (a, b) => order.indexOf(severityOf(a)) - order.indexOf(severityOf(b)),
  );
  const hasError = sorted.some((error) => severityOf(error) === "error");

  return (
    <section>
      <h2 className="mb-4 text-[16px] font-semibold text-text-base">
        {hasError ? t("plugins.loadError") : t("plugins.loadDiagnostics")}
      </h2>
      <div className="space-y-2">
        {sorted.map((error, index) => {
          const severity = severityOf(error);
          const styles = severityStyles[severity];
          return (
            <div
              key={`${error.kind}-${index}`}
              className={`rounded-lg border px-3 py-2 text-[12px] ${styles.container}`}
            >
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-medium">{error.kind}</span>
                <MiniBadge>{t(styles.label)}</MiniBadge>
                {error.component && <MiniBadge>{error.component}</MiniBadge>}
              </div>
              <div className="mt-1">{error.message}</div>
              {error.path && <div className="mt-1 font-mono text-[11px]">{error.path}</div>}
            </div>
          );
        })}
      </div>
    </section>
  );
}

function DependentsSection({ plugin }: { plugin: Plugin }) {
  const { t } = useTranslation();
  return (
    <section className="mb-[22px]">
      <h2 className="mb-4 text-[16px] font-semibold text-text-base">{t("plugins.affectedPlugins")}</h2>
      <div className="space-y-2">
        {plugin.required_by.map((dependent) => (
          <div
            key={dependent.id}
            className="flex items-center justify-between gap-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-3 text-[13px]"
          >
            <div className="min-w-0">
              <div className="truncate font-medium text-text-base">{dependent.display_name}</div>
              <div className="truncate text-[12px] text-text-secondary">{dependent.id}</div>
            </div>
            <MiniBadge tone="warn">{t("plugins.dependsOnThis")}</MiniBadge>
          </div>
        ))}
      </div>
    </section>
  );
}

function OutputStylesSection({ styles }: { styles: PluginOutputStyle[] }) {
  const { t } = useTranslation();
  return (
    <section className="mb-[22px]">
      <h2 className="mb-4 text-[16px] font-semibold text-text-base">{t("plugins.outputStyles")}</h2>
      <div className="space-y-3">
        {styles.map((style) => (
          <div
            key={style.name}
            className="rounded-lg border border-border-theme bg-white px-4 py-3"
          >
            <div className="flex items-start justify-between gap-4">
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <div className="truncate text-[14px] font-medium text-text-base">
                    {style.name}
                  </div>
                  {typeof style.force_for_plugin === "boolean" && (
                    <MiniBadge tone={style.force_for_plugin ? "ok" : "neutral"}>
                      {style.force_for_plugin ? t("plugins.forced") : t("plugins.optional")}
                    </MiniBadge>
                  )}
                </div>
                <div className="mt-1 text-[12px] leading-5 text-text-secondary">
                  {style.description}
                </div>
              </div>
              {style.source_path && (
                <div className="shrink-0 font-mono text-[11px] text-text-tertiary">
                  {style.source_path}
                </div>
              )}
            </div>
            <details className="mt-3">
              <summary className="cursor-pointer text-[12px] text-primary">
                {t("plugins.previewPrompt")}
              </summary>
              <pre className="mt-2 whitespace-pre-wrap rounded-md bg-gray-50 px-3 py-2 text-[12px] leading-6 text-text-base">
                {style.prompt}
              </pre>
            </details>
          </div>
        ))}
      </div>
    </section>
  );
}

function ConfirmDialog({
  action,
  busy,
  onClose,
  onConfirm,
}: {
  action: PendingConfirmAction;
  busy: boolean;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  const blocked = Boolean(action.dependents?.length);
  const toneClass =
    action.tone === "danger"
      ? "border-red-200 bg-red-50 text-red-700"
      : "border-amber-200 bg-amber-50 text-amber-800";

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogContent className="max-w-[640px]">
        <DialogHeader>
          <div>
            <DialogTitle>{action.title}</DialogTitle>
            <DialogDescription>{action.message}</DialogDescription>
          </div>
          <Button variant="ghost" size="icon" disabled={busy} onClick={onClose} aria-label={t("plugins.close")}>
            <X className="h-4 w-4" aria-hidden="true" />
          </Button>
        </DialogHeader>

        <div className="min-h-0 flex-1 overflow-y-auto custom-scrollbar px-6 py-5">
          <div className={`mb-5 rounded-lg border px-4 py-3 ${toneClass}`}>
            <div className="text-[13px] font-medium">
              {blocked
                ? t("plugins.confirm.impactEnabled")
                : action.tone === "danger"
                  ? t("plugins.confirm.irreversible")
                  : t("plugins.confirm.continue")}
            </div>
          </div>

          {blocked && action.dependents && action.dependents.length > 0 && (
            <section>
              <h3 className="mb-3 text-[14px] font-semibold text-text-base">{t("plugins.affectedPlugins")}</h3>
              <div className="space-y-2">
                {action.dependents.map((dependent) => (
                  <div
                    key={dependent.id}
                    className="rounded-lg border border-border-theme px-3 py-2 text-[12px]"
                  >
                    <div className="font-medium text-text-base">{dependent.display_name}</div>
                    <div className="mt-1 break-words text-text-secondary">{dependent.id}</div>
                  </div>
                ))}
              </div>
            </section>
          )}
        </div>

        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onClose}>
            {t("plugins.cancel")}
          </Button>
          <Button
            variant={action.tone === "danger" ? "destructive" : "default"}
            disabled={busy}
            onClick={onConfirm}
          >
            {busy ? t("plugins.processing") : action.submitLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function CreateDialog({
  draft,
  onChange,
  onClose,
  onSubmit,
}: {
  draft: CreatePluginDraft;
  onChange: (draft: CreatePluginDraft) => void;
  onClose: () => void;
  onSubmit: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Modal
      title={t("plugins.createPlugin")}
      onClose={onClose}
      onSubmit={onSubmit}
      submitLabel={t("plugins.create")}
      disabled={!draft.name?.trim()}
    >
      <Field label={t("plugins.fields.name")}>
        <Input
          value={draft.name || ""}
          onChange={(event) => onChange({ ...draft, name: event.target.value })}
          placeholder="office-helper"
        />
      </Field>
      <Field label={t("plugins.fields.description")}>
        <Textarea
          value={draft.description || ""}
          onChange={(event) => onChange({ ...draft, description: event.target.value })}
          placeholder={t("plugins.fields.descriptionPlaceholder")}
        />
      </Field>
      <Field label={t("plugins.fields.directory")}>
        <Input
          value={draft.directory || ""}
          onChange={(event) => onChange({ ...draft, directory: event.target.value })}
          placeholder="office-helper"
        />
      </Field>
      <Field label={t("plugins.fields.category")}>
        <Input
          value={draft.category || ""}
          onChange={(event) => onChange({ ...draft, category: event.target.value })}
          placeholder="Developer Tools"
        />
      </Field>
    </Modal>
  );
}

function PluginScanDialog({
  action,
  busy,
  onClose,
  onConfirm,
}: {
  action: PendingScanAction;
  busy: boolean;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  const { report } = action;
  const blocked = report.errors.length > 0;
  const highCount = highRiskCount(report);

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogContent className="max-w-[760px]">
        <DialogHeader>
          <div>
            <DialogTitle>{action.title}</DialogTitle>
            <DialogDescription>
                {t("plugins.scan.warning")}
            </DialogDescription>
          </div>
          <Button variant="ghost" size="icon" disabled={busy} onClick={onClose} aria-label={t("plugins.close")}>
            <X className="h-4 w-4" aria-hidden="true" />
          </Button>
        </DialogHeader>

        <div className="min-h-0 flex-1 overflow-y-auto custom-scrollbar px-6 py-5">
          <div
            className={`mb-5 rounded-lg border px-4 py-3 ${
              blocked
                ? "border-red-200 bg-red-50 text-red-700"
                : highCount > 0
                  ? "border-amber-200 bg-amber-50 text-amber-800"
                  : "border-emerald-200 bg-emerald-50 text-emerald-700"
            }`}
          >
            <div className="flex items-center gap-2 text-[13px] font-medium">
              {blocked ? (
                <CircleAlert className="h-4 w-4" aria-hidden="true" />
              ) : highCount > 0 ? (
                <TriangleAlert className="h-4 w-4" aria-hidden="true" />
              ) : (
                <CircleCheck className="h-4 w-4" aria-hidden="true" />
              )}
              {blocked
                ? t("plugins.scan.blocked")
                : highCount > 0
                  ? t("plugins.scan.highRisk", {count: highCount})
                  : t("plugins.scan.safe")}
            </div>
          </div>

          {action.authenticationHint && !blocked && (
            <div className="mb-5 rounded-lg border border-sky-200 bg-sky-50 px-4 py-3 text-[13px] leading-5 text-sky-800">
              <div className="mb-1 flex items-center gap-2 font-medium">
                <KeyRound className="h-4 w-4" aria-hidden="true" />
                {t("plugins.scan.authPolicy")}
              </div>
              <div>{action.authenticationHint}</div>
            </div>
          )}

          <div className="mb-5 grid grid-cols-2 gap-3 md:grid-cols-4">
            <ScanMetric label="Manifest" value={report.manifest_ok ? t("plugins.valid") : t("plugins.invalid")} />
            <ScanMetric label={t("plugins.plugin")} value={report.plugin_name || "-"} />
            <ScanMetric label={t("plugins.file")} value={String(report.file_count)} />
            <ScanMetric label={t("plugins.size")} value={formatBytes(report.total_bytes)} />
          </div>

          {report.component_summaries.length > 0 && (
            <section className="mb-5">
              <div className="mb-3 flex items-center justify-between">
                <h3 className="text-[14px] font-semibold text-text-base">{t("plugins.capabilitySummary")}</h3>
                <span className="text-[12px] text-text-secondary">
                  {t("plugins.itemCount", {count: report.component_summaries.length})}
                </span>
              </div>
              <div className="space-y-2">
                {report.component_summaries.map((summary, index) => (
                  <div
                    key={`${summary.kind}-${summary.name}-${index}`}
                    className="rounded-lg border border-border-theme px-3 py-3 text-[12px]"
                  >
                    <div className="mb-1 flex flex-wrap items-center gap-2">
                      <MiniBadge tone="neutral">{componentKindLabel(summary.kind, t)}</MiniBadge>
                      <span className="font-medium text-text-base">{summary.name}</span>
                    </div>
                    <div className="leading-5 text-text-secondary">{summary.description}</div>
                    {summary.details.length > 0 && (
                      <div className="mt-2 flex flex-wrap gap-2">
                        {summary.details.map((detail) => (
                          <MiniBadge key={detail} tone="neutral">
                            {detail}
                          </MiniBadge>
                        ))}
                      </div>
                    )}
                    {summary.path && (
                      <div className="mt-2 break-words font-mono text-[11px] text-text-tertiary">
                        {summary.path}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            </section>
          )}

          <div className="mb-5 grid grid-cols-[110px_1fr] gap-x-5 gap-y-3 text-[13px]">
            <Info label={t("plugins.infoFields.origin")} value={report.source_dir} mono />
          </div>

          <section className="mb-5">
            <div className="mb-3 flex items-center justify-between">
              <h3 className="text-[14px] font-semibold text-text-base">{t("plugins.risks")}</h3>
              <span className="text-[12px] text-text-secondary">{t("plugins.itemCount", {count: report.risks.length})}</span>
            </div>
            {report.risks.length === 0 ? (
              <EmptyState text={t("plugins.noRisks")} />
            ) : (
              <div className="space-y-2">
                {sortedRisks(report.risks).map((risk, index) => (
                  <div
                    key={`${risk.severity}-${risk.category}-${risk.title}-${index}`}
                    className="rounded-lg border border-border-theme px-3 py-3 text-[12px]"
                  >
                    <div className="mb-1 flex flex-wrap items-center gap-2">
                      <SeverityBadge severity={risk.severity} />
                      <span className="font-medium text-text-base">{risk.title}</span>
                      <span className="text-text-tertiary">{risk.category}</span>
                    </div>
                    <div className="leading-5 text-text-secondary">{risk.detail}</div>
                    {risk.path && (
                      <div className="mt-2 break-words font-mono text-[11px] text-text-tertiary">
                        {risk.path}
                      </div>
                    )}
                  </div>
                ))}
              </div>
            )}
          </section>

          {report.errors.length > 0 && (
            <section>
              <h3 className="mb-3 text-[14px] font-semibold text-text-base">{t("plugins.blockingErrors")}</h3>
              <div className="space-y-2">
                {report.errors.map((item, index) => (
                  <div
                    key={`${item}-${index}`}
                    className="rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-[12px] text-red-700"
                  >
                    {item}
                  </div>
                ))}
              </div>
            </section>
          )}
        </div>

        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onClose}>
            {blocked ? t("plugins.close") : t("plugins.cancel")}
          </Button>
          {!blocked && (
            <Button disabled={busy} onClick={onConfirm}>
              {busy ? t("plugins.installing") : action.submitLabel}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Modal({
  title,
  children,
  onClose,
  onSubmit,
  submitLabel,
  disabled,
}: {
  title: string;
  children: ReactNode;
  onClose: () => void;
  onSubmit: () => void;
  submitLabel: string;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent className="max-w-[620px] rounded-3xl">
        <DialogHeader className="border-0 px-[22px] pt-[22px] pb-0">
          <DialogTitle>{title}</DialogTitle>
          <Button variant="ghost" size="icon" onClick={onClose} aria-label={t("plugins.close")}>
            <X className="h-4 w-4" aria-hidden="true" />
          </Button>
        </DialogHeader>
        <div className="min-h-0 space-y-5 overflow-y-auto px-[22px] py-5 [&_input]:h-10 [&_input]:rounded-xl [&_textarea]:min-h-24 [&_textarea]:rounded-xl">{children}</div>
        <DialogFooter className="border-0 px-[22px] pt-0 pb-[22px]">
          <Button variant="ghost" onClick={onClose}>
            {t("plugins.cancel")}
          </Button>
          <Button disabled={disabled} onClick={onSubmit}>
            {submitLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function ScanMetric({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0 rounded-lg border border-border-theme px-3 py-3">
      <div className="text-[11px] uppercase tracking-wide text-text-secondary">{label}</div>
      <div className="mt-1 truncate text-[13px] font-semibold text-text-base">{value}</div>
    </div>
  );
}

function PluginIcon({ plugin, size = "md" }: { plugin: PluginSummary | Plugin; size?: "md" | "lg" }) {
  const Icon = iconForPlugin(plugin);
  const large = size === "lg";
  const assetPath = plugin.icon_path || plugin.logo_path;
  const assetUrl = assetPath && isTauri() ? convertFileSrc(assetPath) : null;
  const [assetFailed, setAssetFailed] = useState(false);
  const color = plugin.brand_color || "var(--theme-accent)";

  useEffect(() => setAssetFailed(false), [assetPath]);

  if (assetUrl && !assetFailed) {
    return (
      <div
        className={`${large ? "size-[50px]" : "size-10"} flex shrink-0 items-center justify-center overflow-hidden rounded-xl bg-elevated-bg`}
      >
        <img
          src={assetUrl}
          alt={`${plugin.display_name} Logo`}
          className="h-full w-full object-contain"
          onError={() => setAssetFailed(true)}
        />
      </div>
    );
  }

  return (
    <div
      className={`${large ? "size-[50px]" : "size-10"} flex shrink-0 items-center justify-center rounded-xl`}
      style={{ backgroundColor: `color-mix(in srgb, ${color} 15%, transparent)`, color }}
    >
      <Icon className="size-[18px]" strokeWidth={1.8} aria-hidden="true" />
    </div>
  );
}

function iconForPlugin(plugin: PluginSummary | Plugin): LucideIcon {
  const name = `${plugin.name} ${plugin.display_name}`.toLowerCase();
  if (name.includes("browser") || name.includes("chrome")) return MousePointer2;
  if (name.includes("computer")) return Monitor;
  if (name.includes("office") || name.includes("doc")) return FileText;
  if (name.includes("meeting") || name.includes("record")) return Mic;
  if (plugin.hook_count > 0) return Anchor;
  if (plugin.mcp_server_count > 0) return Plug;
  if (plugin.skill_count > 0) return WandSparkles;
  if ((plugin.output_style_count ?? 0) > 0) return Pen;
  return Puzzle;
}

function StatusBadge({ plugin }: { plugin: PluginSummary | Plugin }) {
  const { t } = useTranslation();
  if (!plugin.available) return <MiniBadge tone="warn">{t("plugins.unavailable")}</MiniBadge>;
  if (plugin.enabled) return <MiniBadge tone="ok">{t("plugins.enabled")}</MiniBadge>;
  return <MiniBadge>{t("plugins.disabled")}</MiniBadge>;
}

function MiniBadge({
  children,
  tone = "neutral",
}: {
  children: ReactNode;
  tone?: "neutral" | "ok" | "warn" | "info" | "danger";
}) {
  let cls = "bg-gray-100 text-text-secondary";
  switch (tone) {
    case "ok":
      cls = "bg-emerald-50 text-emerald-700";
      break;
    case "warn":
      cls = "bg-amber-50 text-amber-700";
      break;
    case "info":
      cls = "bg-sky-50 text-sky-700";
      break;
    case "danger":
      cls = "bg-red-50 text-red-700";
      break;
    default:
      break;
  }
  return <span className={`rounded-full px-2 py-0.5 text-[11px] ${cls}`}>{children}</span>;
}

function PluginStateBadges({ plugin }: { plugin: Plugin }) {
  const { t } = useTranslation();
  return (
    <div className="mt-2 flex flex-wrap gap-1.5">
      <MiniBadge tone={pluginStateTone(plugin.state)}>{pluginStateLabel(plugin.state, t)}</MiniBadge>
      <MiniBadge tone={pluginHealthTone(plugin.health_status)}>
        {pluginHealthLabel(plugin.health_status, t)}
      </MiniBadge>
      <MiniBadge tone={pluginExecutionTone(plugin.execution_kind)}>
        {pluginExecutionLabel(plugin.execution_kind, t)}
      </MiniBadge>
      <MiniBadge tone={pluginLicenseTone(plugin.license_status)}>
        {pluginLicenseLabel(plugin.license_status, t)}
      </MiniBadge>
      {plugin.runtime_required && (
        <MiniBadge tone={plugin.runtime_available ? "ok" : "warn"}>
          {plugin.runtime_available ? t("plugins.runtimeReady") : t("plugins.runtimeRequired")}
        </MiniBadge>
      )}
      {plugin.has_runtime_payload && <MiniBadge tone="info">{t("plugins.runtimePackage")}</MiniBadge>}
    </div>
  );
}

function Metric({ label, value }: { label: string; value: number }) {
  return (
    <div className="h-[76px] min-w-0 rounded-[14px] border border-border-theme p-3">
      <div className="text-[13px] leading-[18px] text-text-secondary">{label}</div>
      <div className="mt-1 text-xl font-semibold leading-7 text-text-base">{value}</div>
    </div>
  );
}

function Info({ label, value, mono }: { label: string; value: string; mono?: boolean }) {
  return (
    <>
      <div className="text-text-secondary">{label}</div>
      <div className={`${mono ? "font-mono text-[12px]" : ""} min-w-0 break-words text-text-base`}>
        {value}
      </div>
    </>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Label className="block">
      <div className="mb-1.5">{label}</div>
      {children}
    </Label>
  );
}

function EmptyState({ text }: { text: string }) {
  return (
    <div className="rounded-lg border border-dashed border-border-theme px-4 py-8 text-center text-[13px] text-text-secondary">
      {text}
    </div>
  );
}

function SeverityBadge({ severity }: { severity: string }) {
  const { t } = useTranslation();
  const normalized = severity.toLowerCase();
  const cls =
    normalized === "critical"
      ? "bg-red-100 text-red-700"
      : normalized === "high"
        ? "bg-amber-100 text-amber-800"
        : normalized === "medium"
          ? "bg-sky-100 text-sky-700"
          : "bg-gray-100 text-text-secondary";
  return (
    <span className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${cls}`}>
      {severityLabel(normalized, t)}
    </span>
  );
}

function pluginStateLabel(state: Plugin["state"], translate: (key: string) => string): string {
  const labels: Record<string, string> = {
    preparing: "plugins.states.preparing", discovered: "plugins.states.discovered", parsed: "plugins.states.parsed",
    installed: "plugins.states.installed", runtime_ready: "plugins.states.runtimeReady", executable: "plugins.states.executable",
    verified: "plugins.states.verified", incomplete: "plugins.states.incomplete", failed: "plugins.states.failed",
  };
  return labels[state] ? translate(labels[state]) : state;
}

function pluginHealthLabel(status: Plugin["health_status"], translate: (key: string) => string): string {
  const labels: Record<string, string> = {
    ready: "plugins.health.ready", needs_configuration: "plugins.health.needsConfiguration", needs_authorization: "plugins.health.needsAuthorization",
    connection_unavailable: "plugins.health.connectionUnavailable", runtime_unavailable: "plugins.health.runtimeUnavailable", incomplete: "plugins.health.incomplete", failed: "plugins.health.failed", unknown: "plugins.health.unknown",
  };
  return labels[status] ? translate(labels[status]) : status;
}

function pluginExecutionLabel(kind: Plugin["execution_kind"], translate: (key: string) => string): string {
  const labels: Record<string, string> = { host_backed: "plugins.execution.hostBacked", skill_only: "plugins.execution.skillOnly", subprocess: "plugins.execution.subprocess", managed_runtime: "plugins.execution.managedRuntime", mcp_sidecar: "plugins.execution.mcpSidecar" };
  return labels[kind] ? translate(labels[kind]) : kind;
}

function pluginLicenseLabel(status: Plugin["license_status"], translate: (key: string) => string): string {
  const labels: Record<string, string> = { first_party: "plugins.license.firstParty", bundled_third_party: "plugins.license.bundledThirdParty", marketplace_only: "plugins.license.marketplaceOnly", missing: "plugins.license.missing", unknown: "plugins.license.unknown" };
  return labels[status] ? translate(labels[status]) : status;
}

function pluginStateTone(state: Plugin["state"]): "neutral" | "ok" | "warn" | "info" | "danger" {
  switch (state) {
    case "verified":
    case "executable":
      return "ok";
    case "runtime_ready":
      return "info";
    case "incomplete":
      return "warn";
    case "failed":
      return "danger";
    default:
      return "neutral";
  }
}

function pluginHealthTone(
  status: Plugin["health_status"],
): "neutral" | "ok" | "warn" | "info" | "danger" {
  switch (status) {
    case "ready":
      return "ok";
    case "needs_configuration":
    case "needs_authorization":
    case "incomplete":
      return "warn";
    case "connection_unavailable":
    case "runtime_unavailable":
      return "info";
    case "failed":
      return "danger";
    case "unknown":
    default:
      return "neutral";
  }
}

function pluginExecutionTone(
  kind: Plugin["execution_kind"],
): "neutral" | "ok" | "warn" | "info" | "danger" {
  switch (kind) {
    case "host_backed":
    case "skill_only":
      return "ok";
    case "subprocess":
      return "info";
    case "managed_runtime":
      return "warn";
    case "mcp_sidecar":
      return "neutral";
    default:
      return "neutral";
  }
}

function pluginLicenseTone(
  status: Plugin["license_status"],
): "neutral" | "ok" | "warn" | "info" | "danger" {
  switch (status) {
    case "first_party":
      return "ok";
    case "bundled_third_party":
      return "info";
    case "marketplace_only":
      return "warn";
    case "missing":
      return "danger";
    case "unknown":
    default:
      return "neutral";
  }
}

function originLabel(origin: string, translate: (key: string) => string): string {
  switch (origin) {
    case "builtin": return translate("plugins.originTabs.builtin");
    case "workspace": return translate("plugins.originTabs.workspace");
    case "personal": return translate("plugins.originTabs.personal");
    case "session": return translate("plugins.origin.session");
    default:
      return origin;
  }
}

function highRiskCount(report: PluginScanReport): number {
  return report.risks.filter((risk) =>
    ["high", "critical"].includes(risk.severity.toLowerCase()),
  ).length;
}

function sortedRisks(risks: PluginScanReport["risks"]): PluginScanReport["risks"] {
  const rank: Record<string, number> = {
    critical: 0,
    high: 1,
    medium: 2,
    low: 3,
  };
  return [...risks].sort((a, b) => {
    const left = rank[a.severity.toLowerCase()] ?? 9;
    const right = rank[b.severity.toLowerCase()] ?? 9;
    return left - right || a.category.localeCompare(b.category) || a.title.localeCompare(b.title);
  });
}

function severityLabel(severity: string, translate: (key: string) => string): string {
  switch (severity) {
    case "critical": return translate("plugins.severity.critical");
    case "high": return translate("plugins.severity.high");
    case "medium": return translate("plugins.severity.medium");
    case "low": return translate("plugins.severity.low");
    default:
      return severity;
  }
}

function componentKindLabel(kind: string, translate: (key: string) => string): string {
  switch (kind) {
    case "skill": return translate("plugins.metrics.skills");
    case "command": return translate("plugins.metrics.commands");
    case "agent":
      return "Agent";
    case "output-style": return translate("plugins.outputStyle");
    default:
      return kind;
  }
}

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let index = 0;
  while (value >= 1024 && index < units.length - 1) {
    value /= 1024;
    index += 1;
  }
  return `${value.toFixed(value >= 10 || index === 0 ? 0 : 1)} ${units[index]}`;
}

function categoryLabel(category: string, translate: (key: string) => string): string {
  switch (category) {
    case "Featured": return translate("plugins.categories.featured");
    case "Productivity": return translate("plugins.categories.productivity");
    case "Developer Tools": return translate("plugins.categories.developerTools");
    case "Data & Analytics": return translate("plugins.categories.dataAnalytics");
    case "Creativity": return translate("plugins.categories.creativity");
    case "Security": return translate("plugins.categories.security");
    case "Other": return translate("plugins.categories.other");
    default:
      return category;
  }
}
