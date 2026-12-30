import { useTranslation } from "react-i18next";
import { useEffect, useState, type FormEvent } from "react";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { searchHarnessModelCatalog, type HarnessCatalogModel } from "../../harnessModelsApi";
import { Switch } from "../shadcn/switch";
import { HARNESS_PROTOCOLS, HARNESS_THINKING_LEVELS, type HarnessModelInput, type HarnessModelView,
  type HarnessProtocol, type HarnessThinkingLevel, type HarnessReasoningEfforts, type HarnessThinkingFormat } from "../../harnessModelsApi";

const PROTOCOL_LABEL = { responses: "Responses", chat_completions: "Chat Completions", messages: "Messages" };

type Props = {
  model: HarnessModelView;
  onSave: (input: HarnessModelInput) => Promise<void>;
  onCancel: () => void;
};

export function HarnessModelEditor({ model, onSave, onCancel }: Props) {
  const { t, i18n } = useTranslation();
  const LEVEL_LABEL = { off: t("settings.modelEditor.off"), low: t("settings.modelEditor.low"), medium: t("settings.modelEditor.medium"), high: t("settings.modelEditor.high"), max: t("settings.modelEditor.max") };
  const MODE_LABEL = { inherit: t("settings.modelEditor.inherit"), disabled: t("settings.modelEditor.disabled"), custom: t("settings.modelEditor.custom") };
  const FORMAT_LABEL = { auto: t("settings.modelEditor.auto"), effort_only: t("settings.modelEditor.effortOnly"), enabled: t("settings.modelEditor.enabled"), adaptive: t("settings.modelEditor.adaptive"), budget: t("settings.modelEditor.budget") };
  type ReasoningMode = keyof typeof MODE_LABEL;
  const [name, setName] = useState(model.displayName);
  const [protocol, setProtocol] = useState<HarnessProtocol | null>(model.protocol);
  const [context, setContext] = useState(String(model.contextWindow));
  const [output, setOutput] = useState(String(model.outputLimit));
  const [useFullContext, setUseFullContext] = useState(model.useFullContext ?? false);
  const [catalogModelId, setCatalogModelId] = useState(model.catalogModelId ?? "");
  const [catalogQuery, setCatalogQuery] = useState(model.modelName);
  const [catalogChoices, setCatalogChoices] = useState<HarnessCatalogModel[]>([]);
  const [mode, setMode] = useState<ReasoningMode>(model.reasoningEfforts === undefined
    ? "inherit" : model.reasoningEfforts === false ? "disabled" : "custom");
  const [efforts, setEfforts] = useState<Exclude<HarnessReasoningEfforts, false>>(
    model.reasoningEfforts || model.effectiveReasoningEfforts || { off: null, low: "low", medium: "medium", high: "high" });
  const [defaultEffort, setDefaultEffort] = useState<HarnessThinkingLevel | "model_default">(
    model.defaultReasoningEffort ?? "model_default");
  const [format, setFormat] = useState<HarnessThinkingFormat | "auto">(model.thinkingFormat ?? "auto");
  const [inlineThinkingTags, setInlineThinkingTags] = useState(model.inlineThinkingTags ?? false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const offeredEfforts = mode === "custom" ? efforts : mode === "inherit" ? model.effectiveReasoningEfforts : false;
  const protocolContextWindow = model.protocolContextWindow ?? model.contextWindow;
  const effectiveContextWindow = useFullContext
    ? protocolContextWindow
    : Math.min(protocolContextWindow, 272_000);

  useEffect(() => {
    const query = catalogQuery.trim();
    if (!query) {
      setCatalogChoices([]);
      return;
    }
    const timer = window.setTimeout(() => {
      void searchHarnessModelCatalog(query, 40)
        .then(setCatalogChoices)
        .catch(() => setCatalogChoices([]));
    }, 180);
    return () => window.clearTimeout(timer);
  }, [catalogQuery]);

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (saving) return;
    const contextWindow = Number(context);
    const outputLimit = Number(output);
    if (!name.trim() || !Number.isSafeInteger(contextWindow) || contextWindow <= 0
      || !Number.isSafeInteger(outputLimit) || outputLimit <= 0 || outputLimit > 0xffffffff) {
      setError(t("settings.modelEditor.invalid"));
      return;
    }
    if (mode === "custom" && (!Object.keys(efforts).some(level => level !== "off")
      || Object.entries(efforts).some(([level, wire]) => wire === null ? level !== "off" : !wire?.trim()))) {
      setError(t("settings.modelEditor.invalidEfforts"));
      return;
    }
    if (mode !== "disabled"
      && defaultEffort !== "model_default"
      && (!offeredEfforts || !Object.prototype.hasOwnProperty.call(offeredEfforts, defaultEffort))) {
      setError(t("settings.modelEditor.invalidDefault"));
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await onSave({
        providerId: model.providerId, modelName: model.modelName, displayName: name.trim(),
        protocol, contextWindow, outputLimit, useFullContext,
        catalogModelId: catalogModelId || null,
        inlineThinkingTags,
        ...(mode === "inherit" ? {} : { reasoningEfforts: mode === "disabled" ? false : efforts }),
        defaultReasoningEffort: mode === "disabled" || defaultEffort === "model_default" ? null : defaultEffort,
        thinkingFormat: format === "auto" ? null : format,
      });
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setSaving(false);
    }
  };

  return (
    <form onSubmit={save} className="flex min-h-0 flex-col">
      <div className="min-h-0 overflow-y-auto px-6">
        <div className="mb-5 w-fit max-w-full break-all rounded-full bg-ui-tint px-2.5 py-1 text-xs font-medium">{model.modelName}</div>
        {error && <div role="alert" className="text-sm text-red-700">{error}</div>}
        <div className="grid grid-cols-2 gap-x-3 gap-y-5 max-sm:grid-cols-1">
          <div className="flex min-w-0 flex-col gap-2">
            <Label htmlFor="model-name">{t("settings.modelEditor.name")}</Label>
            <Input id="model-name" value={name} disabled={saving} onChange={event => setName(event.target.value)} />
          </div>
          <div className="flex min-w-0 flex-col gap-2">
            <Label>{t("settings.modelEditor.protocol")}</Label>
            <Select value={protocol ?? "inherit"} onValueChange={value => setProtocol(value === "inherit" ? null : value as HarnessProtocol)}>
              <SelectTrigger className="bg-hover-bg" disabled={saving}><SelectValue placeholder={protocol ? PROTOCOL_LABEL[protocol] : t("settings.modelEditor.inheritProvider")} /></SelectTrigger>
              <SelectContent>
                <SelectItem value="inherit">{t("settings.modelEditor.inheritProvider")}</SelectItem>
                {HARNESS_PROTOCOLS.map(value => <SelectItem key={value} value={value}>{PROTOCOL_LABEL[value]}</SelectItem>)}
              </SelectContent>
            </Select>
          </div>
          <div className="col-span-full grid grid-cols-[minmax(0,1fr)_188px] items-center gap-x-3 gap-y-2 max-sm:grid-cols-1">
            <Label className="col-span-full">{t("settings.modelEditor.match")}</Label>
            <Input value={catalogQuery} disabled={saving} onChange={event => setCatalogQuery(event.target.value)} placeholder={t("settings.modelEditor.search")} />
            <Select value={catalogModelId || "auto"} onValueChange={value => setCatalogModelId(value === "auto" ? "" : value)}>
              <SelectTrigger disabled={saving}><SelectValue placeholder={t("settings.modelEditor.autoMatch")} /></SelectTrigger>
              <SelectContent>
                <SelectItem value="auto">{t("settings.modelEditor.autoModel")}</SelectItem>
                {catalogModelId && !catalogChoices.some(choice => `${choice.vendorId}/${choice.modelId}` === catalogModelId) && (
                  <SelectItem value={catalogModelId}>{catalogModelId}</SelectItem>
                )}
                {catalogChoices.map(choice => {
                  const id = `${choice.vendorId}/${choice.modelId}`;
                  return <SelectItem key={id} value={id}>{choice.modelName} · {choice.vendorName}</SelectItem>;
                })}
              </SelectContent>
            </Select>
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="model-context">{t("settings.modelEditor.context")}</Label>
            <Input id="model-context" inputMode="numeric" value={context} disabled={saving} onChange={event => setContext(event.target.value)} />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="model-output">{t("settings.modelEditor.output")}</Label>
            <Input id="model-output" inputMode="numeric" value={output} disabled={saving} onChange={event => setOutput(event.target.value)} />
          </div>
        </div>
        <div className="model-options mt-5 divide-y divide-border-theme">
          <div className="flex items-center justify-between gap-4">
            <div className="grid gap-1">
              <Label htmlFor="model-use-full-context">{t("settings.modelEditor.fullContext")}</Label>
              <p className="text-xs text-text-secondary">
                {t("settings.modelEditor.windowHint", {
                  current: effectiveContextWindow.toLocaleString(i18n.language),
                  full: protocolContextWindow.toLocaleString(i18n.language),
                })}
              </p>
            </div>
            <Switch id="model-use-full-context" checked={useFullContext} disabled={saving}
              aria-label={t("settings.modelEditor.fullWindow")}
              onCheckedChange={setUseFullContext} />
          </div>
          <div className="model-option-select">
            <Label htmlFor="model-reasoning-mode">{t("settings.modelEditor.thinking")}</Label>
            <Select value={mode} onValueChange={value => setMode(value as ReasoningMode)}>
              <SelectTrigger id="model-reasoning-mode" disabled={saving}><SelectValue placeholder={MODE_LABEL[mode]} /></SelectTrigger>
              <SelectContent>
                {Object.entries(MODE_LABEL).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}
              </SelectContent>
            </Select>
          </div>
          {mode !== "disabled" && <div className="model-option-select">
            <Label>{t("settings.modelEditor.format")}</Label>
            <Select value={format} onValueChange={value => setFormat(value as typeof format)}>
              <SelectTrigger disabled={saving}><SelectValue placeholder={FORMAT_LABEL[format]} /></SelectTrigger>
              <SelectContent>{Object.entries(FORMAT_LABEL).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
            </Select>
          </div>}
          <div className="flex items-center justify-between gap-3">
            <Switch className="order-1" id="model-inline-thinking-tags" checked={inlineThinkingTags} disabled={saving}
              onCheckedChange={checked => setInlineThinkingTags(checked === true)} />
            <div className="grid gap-1">
              <Label htmlFor="model-inline-thinking-tags">{t("settings.modelEditor.extract")}</Label>
              <p className="text-xs text-text-secondary">{t("settings.modelEditor.extractHint")}</p>
            </div>
          </div>
          {mode === "custom" && <fieldset className="space-y-2" disabled={saving}>
            <legend className="mb-2 text-sm font-medium">{t("settings.modelEditor.levels")}</legend>
            {HARNESS_THINKING_LEVELS.map((level: HarnessThinkingLevel) => {
              const enabled = Object.prototype.hasOwnProperty.call(efforts, level);
              return <div key={level} className="grid grid-cols-[108px_1fr] items-center gap-3">
                <Label className="flex items-center gap-2" htmlFor={`model-level-${level}`}>
                  <Checkbox id={`model-level-${level}`} checked={enabled} disabled={saving} onCheckedChange={checked => setEfforts(current => {
                    const next = { ...current };
                    if (checked === true) next[level] = level === "off" ? null : level;
                    else delete next[level];
                    return next;
                  })} />
                  {LEVEL_LABEL[level]} · {level}
                </Label>
                <Input id={`model-wire-${level}`} aria-label={t("settings.modelEditor.apiValue", { level })} value={efforts[level] ?? ""}
                  placeholder={level === "off" ? t("settings.modelEditor.omit") : level} disabled={saving || !enabled}
                  onChange={event => setEfforts(current => ({ ...current,
                    [level]: level === "off" && !event.target.value.trim() ? null : event.target.value.trim(),
                  }))} />
              </div>;
            })}
          </fieldset>}
          {mode !== "disabled" && <div className="model-option-select">
            <Label htmlFor="model-reasoning-default">{t("settings.modelEditor.defaultLevel")}</Label>
            <Select value={defaultEffort} onValueChange={value => setDefaultEffort(value as typeof defaultEffort)}>
              <SelectTrigger id="model-reasoning-default" disabled={saving}>
                <SelectValue placeholder={defaultEffort === "model_default" ? t("settings.modelEditor.modelDefault") : LEVEL_LABEL[defaultEffort]} />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="model_default">{t("settings.modelEditor.modelDefault")}</SelectItem>
                {HARNESS_THINKING_LEVELS.filter(level => offeredEfforts && Object.prototype.hasOwnProperty.call(offeredEfforts, level))
                  .map(level => <SelectItem key={level} value={level}>{LEVEL_LABEL[level]} · {level}</SelectItem>)}
              </SelectContent>
            </Select>
          </div>}
        </div>
      </div>
      <div className="flex justify-end gap-2 px-6 pb-6 pt-3">
        <Button variant="ghost" onClick={onCancel} disabled={saving}>{t("settings.modelEditor.cancel")}</Button>
        <Button type="submit" disabled={saving}>{saving ? t("settings.modelEditor.saving") : t("settings.modelEditor.save")}</Button>
      </div>
    </form>
  );
}
