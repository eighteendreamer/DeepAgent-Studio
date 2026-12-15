import { HoverInfo } from "./ui/HoverInfo";
import { useContext, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  FileArchive,
  RefreshCw,
  Search,
  Settings,
  Trash2,
} from "lucide-react";
import type { MarketSkill, Skill, SortBy } from "../types";
import {
  listSkills,
  reloadSkills,
  uninstallSkill,
  installSkillFromZip,
  isTauri,
  skillMarketSearch,
  getSkillInstallAiReviewEnabled,
} from "../api";
import { MarketSkillCard } from "./skills/MarketSkillCard";
import { useListBatch } from "./ui/ListBatch";
import { lazy, Suspense } from "react";
import { SkillsMarketProviderConfig } from "./skills/SkillsMarketProviderConfig";
import { Button } from "./shadcn/button";
import { Input } from "./shadcn/input";
import { Sheet, SheetTrigger } from "./shadcn/sheet";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import { SkillDetailSheet } from "./skills/SkillDetailSheet";
import { visualFor } from "./skills/skillVisual";
import styles from "./skills/SkillsView.module.css";

function useOriginLabel() {
  const { t } = useTranslation();
  return (origin: string): string => {
    switch (origin) {
      case "installed":
        return t("skillsView.origin.installed");
      case "workspace":
        return t("skillsView.origin.workspace");
      case "user":
        return t("skillsView.origin.user");
      case "built_in":
        return t("skillsView.origin.builtIn");
      default:
        return origin;
    }
  };
}

type MarketTab = "market" | "installed";

const MARKET_PAGE_LIMIT = 24;
const MARKET_SORT_BY: SortBy = "stars"; // hardcoded for v1; settings UI is task 21

export function SkillsView() {
  const { t } = useTranslation();
  const originLabel = useOriginLabel();
  const visible = useContext(SurfaceVisibility);
  const container = useRef<HTMLDivElement>(null);

  // ---------------- shared state ----------------
  const [marketTab, setMarketTab] = useState<MarketTab>("installed"); // R8.1: default = installed
  const [search, setSearch] = useState("");

  // ---------------- installed-tab state ----------------
  const [skills, setSkills] = useState<Skill[]>([]);
  const [loading, setLoading] = useState(true);
  const [selected, setSelected] = useState<Skill | null>(null);
  const [detailOpen, setDetailOpen] = useState(false);
  const showDetail = detailOpen && visible && marketTab === "installed";

  useEffect(() => {
    if (!visible || marketTab !== "installed") setDetailOpen(false);
    if (!visible) setProviderConfigOpen(false);
  }, [visible, marketTab]);

  // ---------------- market-tab state ----------------
  const [marketSkills, setMarketSkills] = useState<MarketSkill[]>([]);
  const [marketTotal, setMarketTotal] = useState(0);
  const [marketPage, setMarketPage] = useState(1);
  const [marketHasNext, setMarketHasNext] = useState(false);
  const [marketLoading, setMarketLoading] = useState(false);
  const [marketError, setMarketError] = useState<string | null>(null);
  // Track whether the market tab has run its first search yet, so we trigger
  // the empty-q stars-sorted load lazily on first switch (R8.2).
  const marketLoadedOnce = useRef(false);

  // ---------------- install-dialog state ----------------
  // `installSource` drives the controlled SkillInstallDialog: non-null = open
  // and scanning, null = hidden. `aiReviewEnabled` mirrors the persisted
  // AppSettings value (R10.3 / R10.4) so the dialog can skip the review block
  // entirely when the user opted out.
  const [installSource, setInstallSource] = useState<{
    githubUrl: string;
    skill: MarketSkill;
  } | null>(null);
  const [aiReviewEnabled, setAiReviewEnabled] = useState(true);

  // Provider Config popover toggle (R9.2 / R9.4-R9.6).
  const [providerConfigOpen, setProviderConfigOpen] = useState(false);

  useEffect(() => {
    if (marketTab === "market") void getSkillInstallAiReviewEnabled().then(setAiReviewEnabled);
  }, [marketTab]);

  async function refresh(rescan = false) {
    setLoading(true);
    try {
      const list = rescan ? await reloadSkills() : await listSkills();
      setSkills(list);
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    refresh(false);
  }, []);

  // -- Market: lazy first-load on tab switch; debounced re-search on query --
  useEffect(() => {
    if (marketTab !== "market") return;
    if (!marketLoadedOnce.current) {
      marketLoadedOnce.current = true;
      void runMarketSearch(search, 1, /* append */ false);
      return;
    }
    // Debounce 300ms when the search box changes while we're on the market tab.
    const handle = window.setTimeout(() => {
      void runMarketSearch(search, 1, /* append */ false);
    }, 300);
    return () => window.clearTimeout(handle);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [marketTab, search]);

  async function runMarketSearch(q: string, page: number, append: boolean) {
    setMarketLoading(true);
    setMarketError(null);
    try {
      const data = await skillMarketSearch({
        q: q.trim() || undefined,
        page,
        limit: MARKET_PAGE_LIMIT,
        sortBy: MARKET_SORT_BY,
      });
      setMarketSkills((prev) => (append ? [...prev, ...data.skills] : data.skills));
      setMarketTotal(data.pagination.total);
      setMarketHasNext(data.pagination.hasNext);
      setMarketPage(data.pagination.page);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      setMarketError(msg);
      if (!append) {
        setMarketSkills([]);
        setMarketTotal(0);
        setMarketHasNext(false);
      }
    } finally {
      setMarketLoading(false);
    }
  }

  async function handleLoadMore() {
    if (!marketHasNext || marketLoading) return;
    await runMarketSearch(search, marketPage + 1, /* append */ true);
  }

  async function handleInstallZip() {
    if (!isTauri()) {
      alert("ZIP install requires the desktop app");
      return;
    }
    try {
      const mod = await import("@tauri-apps/plugin-dialog");
      const sel = await mod.open({
        multiple: false,
        filters: [{ name: "Zip Archives", extensions: ["zip"] }],
        title: "Select Skill ZIP",
      });
      if (typeof sel === "string") {
        setLoading(true);
        await installSkillFromZip(sel);
        await refresh(true);
      }
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      alert("Failed to install ZIP: " + msg);
      setLoading(false);
    }
  }

  function handleProviderConfig() {
    setProviderConfigOpen((v) => !v);
  }

  function handleMarketInstall(skill: MarketSkill) {
    // Open the controlled SkillInstallDialog. The dialog kicks off
    // skillMarketScan internally and surfaces the static-scan + AI review.
    setInstallSource({ githubUrl: skill.githubUrl, skill });
  }

  function handleInstallDialogClose(installed: Skill | null) {
    setInstallSource(null);
    if (installed) {
      // Re-list so the freshly installed skill appears in the Installed tab
      // and the market card flips to "✓ Installed".
      void refresh(true);
    }
  }

  // -- Installed tab: client-side filter --
  const filteredInstalled = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return skills;
    return skills.filter(
      (s) =>
        s.name.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q) ||
        s.triggers.some((tp) => tp.toLowerCase().includes(q))
    );
  }, [skills, search]);

  // Lookup of installed skill ids (lowercased) for marking market cards as
  // already-installed (R8.4).
  //
  // SkillsMP returns synthesized ids that look like the GitHub slug
  // (`aidotnet-opencowork-resources-skills-md-to-office-skill-md`), while a
  // locally registered Skill carries a clean id (`md-to-office`). For v1 we
  // fall back to a name-based match: a market skill is considered installed
  // when its `name` equals one of the installed skill ids, lowercased.
  // TODO: revisit when SkillsService.install_from_temp emits a stable cross-
  // origin id mapping.
  const installedNamesSet = useMemo(
    () =>
      new Set<string>(
        skills.flatMap((s) => [s.id.toLowerCase(), s.name.toLowerCase()])
      ),
    [skills]
  );

  function isMarketSkillInstalled(s: MarketSkill): boolean {
    return (
      installedNamesSet.has(s.id.toLowerCase()) ||
      installedNamesSet.has(s.name.toLowerCase())
    );
  }

  function onSelect(skill: Skill) {
    setSelected(skill);
  }

  async function onUninstall(skill: Skill) {
    await uninstallSkill(skill.id);
    if (selected?.id === skill.id) {
      setDetailOpen(false);
    }
    await refresh(false);
  }

  // ---------------- render ----------------
  const toolbarIconBtn =
    "h-8 w-8 bg-ui-tint text-text-secondary hover:bg-ui-tint-strong hover:text-text-base disabled:cursor-not-allowed disabled:opacity-40";

  return (
    <Sheet modal={false} open={showDetail} onOpenChange={setDetailOpen}>
      <div ref={container} data-app-surface="workspace" data-detail-open={showDetail}
        className={`${styles.root} w-full h-full flex bg-bg-base overflow-hidden`}>
        <div className={`${styles.page} min-w-0 flex-1 flex flex-col overflow-y-auto`}>
          {/* Page header */}
          <div className="mb-6 w-full max-w-5xl mx-auto">
            <h1 className="text-3xl font-semibold text-text-base mb-2">{t("skillsView.title")}</h1>
            <p className="text-sm text-text-secondary">
              {t("skillsView.subtitle1")}
              <code className="markdown-inline-code text-[12px] bg-ui-tint px-1.5 py-0.5 rounded">.deepagent/skills</code>
              {t("skillsView.subtitle2")}
            </p>
          </div>

          {/* Top toolbar: tab pills + search + tab-specific actions */}
          <div className="flex items-center justify-between gap-3 w-full max-w-5xl mx-auto mb-6 flex-wrap">
            {/* Tab pills */}
            <div data-app-surface="card" className="inline-flex items-center bg-ui-tint rounded-full p-1">
              <Button variant="ghost" size="sm" aria-pressed={marketTab === "market"}
                onClick={() => { setDetailOpen(false); setMarketTab("market"); }}
                className={`px-4 text-sm rounded-full ${
                  marketTab === "market"
                    ? "bg-ui-tint-strong text-text-base"
                    : "text-text-secondary hover:text-text-base"
                }`}
              >
                {t("skillsView.tab_market")}
              </Button>
              <Button variant="ghost" size="sm" aria-pressed={marketTab === "installed"}
                onClick={() => {
                  setMarketTab("installed");
                  setProviderConfigOpen(false);
                }}
                className={`px-4 text-sm rounded-full ${
                  marketTab === "installed"
                    ? "bg-ui-tint-strong text-text-base"
                    : "text-text-secondary hover:text-text-base"
                }`}
              >
                {t("skillsView.tab_installed")}
              </Button>
            </div>

            <div className="ml-auto flex min-w-0 max-w-full flex-1 flex-wrap items-center justify-end gap-2">
              <div data-app-surface="card" className="flex h-8 w-64 min-w-0 max-w-full flex-1 items-center rounded-lg bg-ui-tint transition-colors duration-150 ease-out focus-within:bg-ui-tint-strong sm:flex-none">
                <Search className="ml-3 h-3.5 w-3.5 shrink-0 text-text-secondary" aria-hidden="true" />
                <Input
                  type="search"
                  placeholder={t("skillsView.market_search_placeholder")}
                  className="h-full min-w-0 flex-1 border-0 bg-transparent pl-2 pr-3 text-[12px] shadow-none"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                />
              </div>

              {marketTab === "installed" && (
                <HoverInfo content={t("skillsView.refresh")}><Button
                  type="button"
                  onClick={() => refresh(true)}

                  aria-label={t("skillsView.refresh")}
                  variant="ghost"
                  size="icon"
                  className={toolbarIconBtn}
                >
                  <RefreshCw className={`h-4 w-4 ${loading ? "animate-spin" : ""}`} aria-hidden="true" />
                </Button></HoverInfo>
              )}

              {marketTab === "installed" && (
                <HoverInfo content="Upload ZIP Skill"><Button
                  type="button"
                  onClick={handleInstallZip}
                  variant="ghost"
                  size="icon"
                  className={toolbarIconBtn}

                  aria-label="Upload ZIP Skill"
                >
                  <FileArchive className="h-4 w-4" aria-hidden="true" />
                </Button></HoverInfo>
              )}

              {marketTab === "market" && (
                <div className="relative">
                  <HoverInfo content={t("skillsView.market_provider_config")}><Button
                    type="button"
                    onClick={handleProviderConfig}
                    variant="ghost"
                    size="icon"
                    className={`${toolbarIconBtn} ${providerConfigOpen ? "bg-ui-tint-strong text-text-base" : ""}`}

                    aria-label={t("skillsView.market_provider_config")}
                    aria-haspopup="dialog"
                    aria-expanded={providerConfigOpen}
                  >
                    <Settings className="h-4 w-4" aria-hidden="true" />
                  </Button></HoverInfo>
                  <SkillsMarketProviderConfig
                    open={providerConfigOpen}
                    onClose={() => setProviderConfigOpen(false)}
                  />
                </div>
              )}
            </div>
          </div>

          {/* Body */}
          {marketTab === "installed" ? (
            <InstalledBody
              key={search}
              loading={loading}
              skills={skills}
              filtered={filteredInstalled}
              selected={showDetail ? selected : null}
              originLabel={originLabel}
              onSelect={onSelect}
              onUninstall={onUninstall}
            />
          ) : (
            <MarketBody
              marketSkills={marketSkills}
              marketTotal={marketTotal}
              marketHasNext={marketHasNext}
              marketLoading={marketLoading}
              marketError={marketError}
              onLoadMore={handleLoadMore}
              onInstall={handleMarketInstall}
              isInstalled={isMarketSkillInstalled}
            />
          )}
        </div>

        <SkillDetailSheet skill={selected} open={showDetail} visible={visible} container={container}
          originLabel={originLabel} onUninstall={onUninstall} />

        {/* Install dialog (controlled by `installSource`) — visible across tabs
            so a transient tab switch doesn't drop a pending scan / review. */}
        {installSource && <Suspense fallback={<span role="status">{t("skillsView.loading")}</span>}><SkillInstallDialog
          source={installSource}
          aiReviewEnabled={aiReviewEnabled}
          onClose={handleInstallDialogClose}
        /></Suspense>}
      </div>
    </Sheet>
  );
}

// =============================================================================
// Installed tab body
// =============================================================================

const SkillInstallDialog = lazy(() => import("./skills/SkillInstallDialog").then(module => ({ default: module.SkillInstallDialog })));

interface InstalledBodyProps {
  loading: boolean;
  skills: Skill[];
  filtered: Skill[];
  selected: Skill | null;
  originLabel: (o: string) => string;
  onSelect: (s: Skill) => void;
  onUninstall: (s: Skill) => void;
}

function InstalledBody({
  loading,
  skills,
  filtered,
  selected,
  originLabel,
  onSelect,
  onUninstall,
}: InstalledBodyProps) {
  const { t } = useTranslation();
  const { rows, more } = useListBatch(filtered);
  return (
    <div className="w-full max-w-5xl mx-auto">
      <h2 className="text-base font-medium text-text-base mb-1">
        {t("skillsView.discoveredCount", { count: filtered.length })}
      </h2>
      <p className="text-xs text-text-secondary mb-4">{t("skillsView.clickToView")}</p>

      {loading && skills.length === 0 ? (
        <div className="text-sm text-text-secondary py-10 text-center">
          {t("skillsView.loading")}
        </div>
      ) : filtered.length === 0 ? (
        <div className="text-sm text-text-secondary py-10 text-center">
          {t("skillsView.noSkills")}
        </div>
      ) : (
        <div className={styles.installedGrid}>
          {rows.map((skill) => {
            const v = visualFor(skill);
            const Icon = v.icon;
            const active = selected?.id === skill.id;
            const builtIn = skill.origin === "built_in";
            return (
              <div
                key={skill.id}
                className={`relative flex min-w-0 items-center rounded-xl transition-colors group ${
                  active ? "bg-ui-tint-strong" : "hover:bg-ui-tint"
                }`}
              >
                <SheetTrigger payload={skill} onClick={() => onSelect(skill)}
                  render={<Button variant="ghost" />}
                  data-skill-trigger={skill.id}
                  className={`h-auto min-w-0 flex-1 justify-start rounded-xl p-3 text-left ${builtIn ? "" : "pr-10"}`}>
                  <div
                    className={`w-10 h-10 rounded-lg flex items-center justify-center flex-shrink-0 mr-2 ${v.bg}`}
                  >
                    <Icon className="h-5 w-5" aria-hidden="true" />
                  </div>
                  <div className="flex-1 min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-[14px] font-medium text-text-base truncate">
                        {skill.name}
                      </span>
                      <span className="text-[10px] text-text-secondary border border-border-theme rounded-full px-1.5 py-0.5 flex-shrink-0">
                        {originLabel(skill.origin)}
                      </span>
                    </div>
                    <div className="text-[12px] text-text-secondary truncate mt-0.5">
                      {skill.description}
                    </div>
                  </div>
                </SheetTrigger>
                {/* R8.7 / R8.8: hide uninstall (✕) for built-in skills */}
                {!builtIn && (
                  <HoverInfo content={t("skillsView.uninstall")}><Button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onUninstall(skill);
                    }}
                    variant="ghost"
                    size="icon"

                    aria-label={t("skillsView.uninstall")}
                    className="absolute right-2 h-7 w-7 text-text-secondary opacity-0 transition-opacity hover:text-red-500 group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:opacity-100"
                  >
                    <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                  </Button></HoverInfo>
                )}
              </div>
            );
          })}
          {more}
        </div>
      )}
    </div>
  );
}

// =============================================================================
// Market tab body
// =============================================================================

interface MarketBodyProps {
  marketSkills: MarketSkill[];
  marketTotal: number;
  marketHasNext: boolean;
  marketLoading: boolean;
  marketError: string | null;
  onLoadMore: () => void;
  onInstall: (s: MarketSkill) => void;
  isInstalled: (s: MarketSkill) => boolean;
}

function MarketBody({
  marketSkills,
  marketTotal,
  marketHasNext,
  marketLoading,
  marketError,
  onLoadMore,
  onInstall,
  isInstalled,
}: MarketBodyProps) {
  const { t } = useTranslation();
  return (
    <div className="w-full max-w-6xl mx-auto">
      {marketError && (
        <div className="text-sm text-red-600 bg-red-50 border border-red-200 rounded-lg px-4 py-3 mb-4">
          {marketError}
        </div>
      )}

      {marketLoading && marketSkills.length === 0 ? (
        <div className="text-sm text-text-secondary py-10 text-center">
          {t("skillsView.market_loading")}
        </div>
      ) : marketSkills.length === 0 ? (
        <div className="text-sm text-text-secondary py-10 text-center">
          {t("skillsView.market_no_results")}
        </div>
      ) : (
        <>
          <div className={styles.marketGrid}>
            {marketSkills.map((skill) => (
              <MarketSkillCard
                key={skill.id}
                skill={skill}
                installed={isInstalled(skill)}
                onInstall={onInstall}
              />
            ))}
          </div>

          {marketHasNext && (
            <div className="flex items-center justify-center mt-6">
              <Button variant="outline"
                onClick={onLoadMore}
                disabled={marketLoading}
                className="px-4 py-2 text-sm rounded-full border border-border-theme bg-white text-text-base hover:bg-black/5 disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
              >
                {marketLoading
                  ? t("skillsView.market_loading")
                  : `${t("skillsView.market_load_more")} (${marketSkills.length}/${marketTotal})`}
              </Button>
            </div>
          )}
        </>
      )}
    </div>
  );
}
