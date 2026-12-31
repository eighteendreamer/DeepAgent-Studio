import { HoverInfo } from "../ui/HoverInfo";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ExternalLink, Pencil, Plus, RefreshCw, Search, Trash2, X } from "lucide-react";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Input } from "../shadcn/input";
import { Dialog, DialogCloseIcon, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { HarnessModelEditor } from "./HarnessModelEditor";
import { HarnessProviderEditor, PROTOCOL_LABEL } from "./HarnessProviderEditor";
import { ProviderLogo } from "./ProviderLogo";
import { message } from "../message";
import { VirtualList, type VirtualListPosition } from "../ui/VirtualList";
import { openExternalUrl } from "../../api";
import {
  fetchHarnessModels, listHarnessModels, listHarnessProviders, removeHarnessProvider,
  saveHarnessProvider, saveHarnessModel, setHarnessModelActive,
  type HarnessModelView, type HarnessProviderInput, type HarnessProviderView,
} from "../../harnessModelsApi";
import "./ModelsSettings.css";

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

const modelKey = (model: HarnessModelView) => model.modelName;

function formatContextWindow(value: number, locale: string): string {
  if (value >= 1_000_000) {
    return `${(value / 1_000_000).toLocaleString(locale, { maximumFractionDigits: 1 })}M`;
  }
  if (value >= 1_000) {
    return `${Math.round(value / 1_000).toLocaleString(locale)}K`;
  }
  return value.toLocaleString(locale);
}

function modelCapabilitySummary(model: HarnessModelView, locale: string, labels: { image: string; reasoning: string }): string {
  const summary = [formatContextWindow(model.protocolContextWindow ?? model.contextWindow, locale)];
  if (model.inputModalities?.includes("image")) summary.push(labels.image);
  if (model.supportsThinking) summary.push(labels.reasoning);
  return summary.join(" · ");
}

const ModelRow = memo(function ModelRow({ model, onEdit, onToggle }: {
  model: HarnessModelView;
  onEdit: (model: HarnessModelView) => void;
  onToggle: (model: HarnessModelView, active: boolean) => void;
}) {
  const { t, i18n } = useTranslation();
  const capability = modelCapabilitySummary(model, i18n.language, {
    image: t("settings.models.imageCapability"),
    reasoning: t("settings.models.reasoningCapability"),
  });
  return <div data-app-surface="card" data-model-name={model.modelName} className="models-table-line items-center border-b border-border-theme py-3">
    <HoverInfo content={model.displayName}>
      <div className="min-w-0 truncate text-[13px] font-medium">{model.displayName}</div>
    </HoverInfo>
    <HoverInfo content={capability}>
      <span className="models-table-capability truncate text-xs text-text-secondary">{capability}</span>
    </HoverInfo>
    <span className="models-table-output truncate text-xs tabular-nums text-text-secondary">{model.outputLimit.toLocaleString(i18n.language)}</span>
    <div className="flex items-center justify-end gap-2">
      <Checkbox aria-label={t("settings.models.activate", { model: model.modelName })} checked={model.active} onCheckedChange={checked => onToggle(model, checked === true)} />
      <HoverInfo content={t("settings.models.editModel")}>
        <Button variant="ghost" size="icon" aria-label={t("settings.models.editModelFor", { model: model.modelName })} onClick={() => onEdit(model)}><Pencil size={16} /></Button>
      </HoverInfo>
    </div>
  </div>;
});

export function ModelsSettings() {
  const { t } = useTranslation();
  const [providers, setProviders] = useState<HarnessProviderView[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [modelCache, setModelCache] = useState<Record<string, HarnessModelView[]>>({});
  const [modelErrors, setModelErrors] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [fetchingId, setFetchingId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<HarnessModelView | null>(null);
  const [providerEditor, setProviderEditor] = useState<{ provider: HarnessProviderView | null } | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [query, setQuery] = useState("");
  const modelRequests = useRef(new Map<string, number>());
  const [providerEditorOpen, setProviderEditorOpen] = useState(false);
  const [modelEditorOpen, setModelEditorOpen] = useState(false);
  const pendingActivations = useRef(new Set<string>());
  const listPositions = useRef(new Map<string, VirtualListPosition>());
  const selected = useMemo(() => providers.find(provider => provider.id === selectedId) ?? null, [providers, selectedId]);
  const models = modelCache[selectedId ?? ""] ?? [];
  const modelsLoading = selectedId !== null && !(selectedId in modelCache) && !modelErrors[selectedId];
  const visibleModels = useMemo(() => models.filter(model => `${model.displayName} ${model.modelName}`.toLowerCase().includes(query.trim().toLowerCase())), [models, query]);
  const positionKey = selectedId ?? "";
  let listPosition = listPositions.current.get(positionKey);
  if (!listPosition) {
    listPosition = { filter: query, top: 0, width: 0, heights: new Map() };
    listPositions.current.set(positionKey, listPosition);
  }
  if (listPosition.filter !== query) {
    listPosition = { ...listPosition, filter: query, top: 0 };
    listPositions.current.set(positionKey, listPosition);
  }

  useEffect(() => {
    let cancelled = false;
    listHarnessProviders().then(next => {
      if (cancelled) return;
      setProviders(next);
      setSelectedId(next[0]?.id ?? null);
    }).catch(failure => { if (!cancelled) setError(errorText(failure)); })
      .finally(() => { if (!cancelled) setLoading(false); });
    return () => { cancelled = true; };
  }, []);

  useEffect(() => {
    // Local registry rows are loaded once per provider. Switching only selects a snapshot.
    // Keep per-provider versions so background replies cannot overwrite a newer mutation.
    for (const provider of providers) {
      if (modelRequests.current.has(provider.id)) continue;
      const request = 1;
      modelRequests.current.set(provider.id, request);
      listHarnessModels(provider.id).then(next => {
        if (modelRequests.current.get(provider.id) === request) {
          setModelCache(current => ({ ...current, [provider.id]: next }));
        }
      }).catch(failure => {
        if (modelRequests.current.get(provider.id) === request) {
          setModelErrors(current => ({ ...current, [provider.id]: errorText(failure) }));
        }
      });
    }
  }, [providers]);

  const editProvider = (provider: HarnessProviderView | null) => {
    setProviderEditor({ provider });
    setProviderEditorOpen(true);
  };
  const editModel = useCallback((model: HarnessModelView) => {
    setEditing(model);
    setModelEditorOpen(true);
  }, []);

  const selectProvider = (provider: HarnessProviderView) => {
    if (provider.id === selectedId) return;
    setError(null);
    setModelEditorOpen(false);
    setQuery("");
    setSelectedId(provider.id);
  };

  const saveProvider = async (input: HarnessProviderInput) => {
    const saved = await saveHarnessProvider(input);
    setProviders(current => [...current.filter(provider => provider.id !== saved.id), saved]
      .sort((a, b) => a.channel.localeCompare(b.channel)));
    selectProvider(saved);
    setProviderEditorOpen(false);
  };

  const remove = async () => {
    if (!selected) return;
    setBusy(true);
    setError(null);
    try {
      await removeHarnessProvider(selected.id);
      const next = providers.filter(provider => provider.id !== selected.id);
      modelRequests.current.set(selected.id, (modelRequests.current.get(selected.id) ?? 0) + 1);
      setProviders(next);
      setModelCache(current => { const updated = { ...current }; delete updated[selected.id]; return updated; });
      listPositions.current.delete(selected.id);
      setSelectedId(next[0]?.id ?? null);
      setQuery("");
      setDeleting(false);
    } catch (failure) {
      setError(errorText(failure));
      setDeleting(false);
    } finally {
      setBusy(false);
    }
  };

  const fetchModels = async () => {
    if (!selectedId || fetchingId) return;
    const providerId = selectedId;
    const request = (modelRequests.current.get(providerId) ?? 0) + 1;
    modelRequests.current.set(providerId, request);
    setFetchingId(providerId);
    setError(null);
    try {
      const next = await fetchHarnessModels(providerId);
      if (request === modelRequests.current.get(providerId)) {
        setModelCache(current => ({ ...current, [providerId]: next }));
        setModelErrors(current => { const updated = { ...current }; delete updated[providerId]; return updated; });
      }
    } catch (failure) {
      if (request === modelRequests.current.get(providerId)) message.error(t("settings.models.fetchFailed", { provider: selected?.channel ?? providerId, error: errorText(failure) }));
    } finally {
      setFetchingId(null);
    }
  };

  const toggleActive = useCallback(async (model: HarnessModelView, active: boolean) => {
    const key = `${model.providerId}:${model.modelName}`;
    if (pendingActivations.current.has(key)) return;
    pendingActivations.current.add(key);
    modelRequests.current.set(model.providerId, (modelRequests.current.get(model.providerId) ?? 0) + 1);
    setError(null);
    setModelErrors(current => {
      if (!(model.providerId in current)) return current;
      const next = { ...current }; delete next[model.providerId]; return next;
    });
    setModelCache(current => ({ ...current, [model.providerId]: (current[model.providerId] ?? []).map(item => item.modelName === model.modelName ? { ...item, active } : item) }));
    try {
      await setHarnessModelActive(model.providerId, model.modelName, active);
    } catch (failure) {
      setModelCache(current => ({ ...current, [model.providerId]: (current[model.providerId] ?? []).map(item => item.modelName === model.modelName ? { ...item, active: model.active } : item) }));
      setModelErrors(current => ({ ...current, [model.providerId]: errorText(failure) }));
    } finally {
      pendingActivations.current.delete(key);
    }
  }, []);
  const renderModel = useCallback((model: HarnessModelView) => <ModelRow model={model} onEdit={editModel} onToggle={toggleActive} />, [editModel, toggleActive]);

  return (
    <div className="models-settings-page models-settings-surface flex h-full min-h-0 min-w-0 flex-col gap-6 overflow-hidden">
      <h1 data-settings-copy className="shrink-0">{t("settings.models.title")}</h1>
      {error && <div role="alert" className="rounded-xl bg-red-50 px-4 py-3 text-sm text-red-700">{error}</div>}
      <div className="models-settings-layout grid min-h-0 min-w-0 flex-1 overflow-hidden">
        <aside aria-label={t("settings.models.providers")} className="models-settings-providers flex min-h-0 min-w-0 flex-col border-r border-border-theme">
          <div className="mb-1 flex shrink-0 items-center justify-between pl-2">
            <span data-settings-copy className="text-xs font-medium text-text-secondary">{t("settings.models.providers")} <span className="ml-1 tabular-nums">{providers.length}</span></span>
            <HoverInfo content={t("settings.models.addProvider")}>
              <Button variant="ghost" size="icon" aria-label={t("settings.models.addProvider")} onClick={() => editProvider(null)} disabled={busy}>
                <Plus size={16} aria-hidden />
              </Button>
            </HoverInfo>
          </div>
          <div data-provider-scroll className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto overscroll-contain">
          {providers.map(provider => (
            <Button key={provider.id} data-app-surface="card" variant="ghost" aria-label={t("settings.models.selectProvider", { provider: provider.channel })} aria-pressed={provider.id === selectedId}
              onClick={() => selectProvider(provider)} disabled={busy}
              className={`h-auto min-w-0 shrink-0 justify-start gap-2.5 rounded-[12px] px-2 py-3 text-left ${provider.id === selectedId ? "bg-hover-bg text-text-base" : "hover:bg-hover-bg"}`}>
              <ProviderLogo logo={provider.logo} name={provider.channel} className="size-8 rounded-lg" />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="truncate text-[13px] font-medium text-text-base">{provider.channel}</span>
                <span className="truncate text-[11px] font-normal text-text-secondary">{provider.enabled ? PROTOCOL_LABEL[provider.protocol] : t("settings.models.disabled")}</span>
              </span>
            </Button>
          ))}
          </div>
        </aside>
        <section className="models-table flex min-h-0 min-w-0 flex-col overflow-hidden">
          {selected ? <>
            <div data-app-surface="card" className="flex shrink-0 items-start gap-3 rounded-lg">
              <ProviderLogo logo={selected.logo} name={selected.channel} className="size-10 rounded-lg" />
              <div className="min-w-0 flex-1 pt-0.5">
                <h3 className="truncate text-base font-semibold">{selected.channel}</h3>
                <div className="mt-1 flex items-center gap-1.5 text-xs text-text-secondary"><span className={`size-1.5 rounded-full ${selected.enabled && selected.hasApiKey ? "bg-emerald-500" : "bg-gray-400"}`} />{!selected.enabled ? t("settings.models.disabled") : selected.hasApiKey ? t("settings.models.configuredKey") : t("settings.models.missingKey")}</div>
              </div>
              <Button variant="secondary" className="preference-action" size="sm" aria-label={t("settings.models.editProvider")} onClick={() => editProvider(selected)} disabled={busy}>{t("settings.models.configure")}</Button>
              <HoverInfo content={t("settings.models.deleteProvider")}>
                <Button variant="ghost" size="icon" className="size-8 hover:text-red-600" aria-label={t("settings.models.deleteProvider")} onClick={() => setDeleting(true)} disabled={busy}><Trash2 size={16} /></Button>
              </HoverInfo>
            </div>
            <div data-app-surface="card" className="mt-3 flex h-9 min-w-0 shrink-0 items-center gap-2 rounded-lg text-xs text-text-secondary">
              <span className="rounded-md bg-hover-bg px-2 py-1">{PROTOCOL_LABEL[selected.protocol]}</span>
              <span className="min-w-0 flex-1 truncate">{selected.modelUrl}</span>
              <span className="flex h-8 w-[104px] shrink-0 justify-end">
                {selected.websiteUrl ? <Button variant="outline" size="sm" className="h-8 gap-1.5 text-text-base" onClick={() => void openExternalUrl(selected.websiteUrl).catch(failure => setError(errorText(failure)))}>{t("settings.models.visitWebsite")}<ExternalLink className="size-3.5" aria-hidden /></Button> : <span aria-hidden="true" />}
              </span>
            </div>
            <div data-app-surface="card" className="mt-5 flex shrink-0 items-center justify-between border-t border-border-theme pt-4">
              <h4 className="text-sm font-semibold">{t("settings.models.models")} <span className="ml-1 font-normal tabular-nums text-text-secondary">{models.filter(model => model.active).length} / {models.length}</span></h4>
              <Button variant="secondary" className="preference-action" size="sm" onClick={fetchModels} disabled={busy || fetchingId !== null || !selected.hasApiKey}>
                <RefreshCw className={`size-3.5 ${fetchingId === selectedId ? "animate-spin" : ""}`} aria-hidden />{t("settings.models.fetchModels")}
              </Button>
            </div>
            <div className="relative mt-4 h-10 shrink-0"><Search className="pointer-events-none absolute left-3 top-3 size-4 text-text-secondary" /><Input aria-label={t("settings.models.searchModels")} value={query} onChange={event => setQuery(event.target.value)} placeholder={t("settings.models.searchModels")} disabled={models.length === 0} className="h-10 pl-9 shadow-none" /></div>
            <div data-app-surface="card" className="models-table-header models-table-line mt-4 shrink-0 items-center rounded-[10px] bg-hover-bg py-2 text-xs text-text-secondary">
              <span>{t("settings.models.models")}</span>
              <span className="models-table-capability">{t("settings.models.capability")}</span>
              <span className="models-table-output">{t("settings.models.outputLimit")}</span>
              <span className="text-right">{t("settings.models.enabled")}</span>
            </div>
            <div aria-busy={modelsLoading} className="relative min-h-0 flex-1">
              <VirtualList key={selectedId} items={visibleModels} itemKey={modelKey} renderItem={renderModel}
                estimatedHeight={53} itemHeight={53} position={listPosition} label={t("settings.models.modelList")} empty={null}
                className="h-full overflow-y-auto overscroll-contain" />
              {modelErrors[selected.id] && <p role="alert" className="absolute inset-x-0 top-0 z-10 rounded-lg bg-elevated-bg px-3 py-2 text-sm text-red-700">{modelErrors[selected.id]}</p>}
              {!modelErrors[selected.id] && modelsLoading && <div className="pointer-events-none absolute inset-0 flex justify-center pt-6 text-sm text-text-secondary">{t("settings.models.loading")}</div>}
              {!modelErrors[selected.id] && !modelsLoading && models.length === 0 && (
                <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 text-text-secondary">
                  <p className="text-sm">{selected.hasApiKey ? t("settings.models.noModels") : t("settings.models.addKeyHint")}</p>
                  {!selected.hasApiKey && <Button variant="outline" size="sm" onClick={() => editProvider(selected)}>{t("settings.models.configureProvider")}</Button>}
                </div>
              )}
              {!modelErrors[selected.id] && !modelsLoading && models.length > 0 && visibleModels.length === 0 && (
                <p className="pointer-events-none absolute inset-x-0 top-0 py-10 text-center text-sm text-text-secondary">{t("settings.models.noMatches")}</p>
              )}
            </div>
          </> : <div className="flex min-h-80 items-center justify-center text-sm text-text-secondary"><p data-settings-copy>{loading ? t("settings.models.loadingProviders") : t("settings.models.addProviderHint")}</p></div>}
        </section>
      </div>
      <Dialog open={providerEditorOpen} onOpenChange={setProviderEditorOpen}>
        <DialogContent className="models-settings-surface max-w-[576px]" aria-labelledby="provider-editor-title" closeOnBackdrop={false}>
          <DialogHeader className="items-center"><DialogTitle id="provider-editor-title">{providerEditor?.provider ? t("settings.models.editProvider") : t("settings.models.addProvider")}</DialogTitle><DialogCloseIcon aria-label={t("settings.models.closeProvider")}><X size={16} strokeWidth={1.8} aria-hidden /></DialogCloseIcon></DialogHeader>
          {providerEditor && <HarnessProviderEditor key={providerEditor.provider?.id ?? "new"} provider={providerEditor.provider} onSave={saveProvider} onCancel={() => setProviderEditorOpen(false)} />}
        </DialogContent>
      </Dialog>
      <Dialog open={deleting} onOpenChange={setDeleting}>
        <DialogContent className="models-settings-surface max-w-[400px]" aria-labelledby="provider-delete-title" closeOnBackdrop={!busy} closeOnEscape={!busy}>
          <DialogHeader><DialogTitle id="provider-delete-title" className="text-base">{t("settings.models.removeTitle", { provider: selected?.channel })}</DialogTitle></DialogHeader>
          <p className="px-6 pb-4 text-sm text-text-secondary">{t("settings.models.removeWarning")}</p>
          <DialogFooter><Button variant="outline" disabled={busy} onClick={() => setDeleting(false)}>{t("feedback.cancel")}</Button><Button variant="destructive" disabled={busy} onClick={remove}>{busy ? t("settings.models.deleting") : t("settings.mcp.delete")}</Button></DialogFooter>
        </DialogContent>
      </Dialog>
      <Dialog open={modelEditorOpen} onOpenChange={setModelEditorOpen}>
        <DialogContent className="models-settings-surface max-w-[596px] max-h-[calc(100dvh-32px)]" aria-labelledby="model-editor-title" closeOnBackdrop={false}>
          <DialogHeader className="items-center"><DialogTitle id="model-editor-title">{t("settings.models.editModel")}</DialogTitle><DialogCloseIcon aria-label={t("settings.models.closeModel")}><X size={16} strokeWidth={1.8} aria-hidden /></DialogCloseIcon></DialogHeader>
          {editing && <HarnessModelEditor key={`${editing.providerId}:${editing.modelName}`} model={editing} onCancel={() => setModelEditorOpen(false)} onSave={async input => {
            modelRequests.current.set(input.providerId, (modelRequests.current.get(input.providerId) ?? 0) + 1);
            const saved = await saveHarnessModel(input);
            setModelCache(current => ({ ...current, [saved.providerId]: (current[saved.providerId] ?? []).map(model => model.modelName === saved.modelName ? saved : model) }));
            setModelEditorOpen(false);
          }} />}
        </DialogContent>
      </Dialog>
    </div>
  );
}
