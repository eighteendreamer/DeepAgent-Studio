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

const LEVEL_LABEL = { off: "关闭", low: "低", medium: "中", high: "高", max: "最高" };
const MODE_LABEL = { inherit: "自动匹配能力", disabled: "无思考控件", custom: "自定义档位" };
type ReasoningMode = keyof typeof MODE_LABEL;
const FORMAT_LABEL = { auto: "自动匹配协议", effort_only: "仅强度参数", enabled: "启用思考与强度参数", adaptive: "自适应思考与强度参数", budget: "思考 Token 预算" };
const PROTOCOL_LABEL = { responses: "Responses", chat_completions: "Chat Completions", messages: "Messages" };

type Props = {
  model: HarnessModelView;
  providerProtocol?: HarnessProtocol;
  onSave: (input: HarnessModelInput) => Promise<void>;
  onCancel: () => void;
};

export function HarnessModelEditor({ model, providerProtocol, onSave, onCancel }: Props) {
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
  const [messagesCacheSystem, setMessagesCacheSystem] = useState(model.messagesCacheSystem ?? false);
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
      setError("填写模型名称与有效的正整数容量");
      return;
    }
    if (mode === "custom" && (!Object.keys(efforts).some(level => level !== "off")
      || Object.entries(efforts).some(([level, wire]) => wire === null ? level !== "off" : !wire?.trim()))) {
      setError("至少配置一个思考档位，API 参数值不能为空；关闭档位留空表示省略参数");
      return;
    }
    if (mode !== "disabled"
      && defaultEffort !== "model_default"
      && (!offeredEfforts || !Object.prototype.hasOwnProperty.call(offeredEfforts, defaultEffort))) {
      setError("默认档位必须是已启用的思考档位");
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
        messagesCacheSystem,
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
    <form onSubmit={save} className="flex min-h-0 flex-col gap-5 overflow-y-auto px-6 pb-6">
      {error && <div role="alert" className="text-sm text-red-700">{error}</div>}
      <div className="grid grid-cols-2 gap-4">
        <div className="col-span-2 flex flex-col gap-1.5">
          <Label htmlFor="model-name">显示名称</Label>
          <Input id="model-name" value={name} disabled={saving} onChange={event => setName(event.target.value)} />
        </div>
        <div className="col-span-2 flex flex-col gap-1.5">
          <Label>协议</Label>
          <Select value={protocol ?? "inherit"} onValueChange={value => setProtocol(value === "inherit" ? null : value as HarnessProtocol)}>
            <SelectTrigger className="rounded-lg bg-hover-bg" disabled={saving}><SelectValue placeholder={protocol ? PROTOCOL_LABEL[protocol] : "继承供应商"} /></SelectTrigger>
            <SelectContent>
              <SelectItem value="inherit">继承供应商</SelectItem>
              {HARNESS_PROTOCOLS.map(value => <SelectItem key={value} value={value}>{PROTOCOL_LABEL[value]}</SelectItem>)}
            </SelectContent>
          </Select>
        </div>
        {(protocol ?? providerProtocol) === "messages" && <div className="col-span-2 flex items-start gap-2">
          <Checkbox id="model-messages-cache-system" checked={messagesCacheSystem} disabled={saving}
            onCheckedChange={checked => setMessagesCacheSystem(checked === true)} />
          <div className="grid gap-1">
            <Label htmlFor="model-messages-cache-system">显式缓存稳定系统提示</Label>
            <p className="text-xs text-text-secondary">适用于支持缓存断点的 Messages 模型。供应商可能对缓存写入单独计费。</p>
          </div>
        </div>}
        <div className="col-span-2 flex flex-col gap-1.5">
          <Label>能力目录匹配</Label>
          <Input value={catalogQuery} disabled={saving} onChange={event => setCatalogQuery(event.target.value)} placeholder="搜索模型目录" />
          <Select value={catalogModelId || "auto"} onValueChange={value => setCatalogModelId(value === "auto" ? "" : value)}>
            <SelectTrigger disabled={saving}><SelectValue placeholder="自动匹配" /></SelectTrigger>
            <SelectContent>
              <SelectItem value="auto">自动匹配模型 ID 与厂商</SelectItem>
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
          <Label htmlFor="model-context">上下文窗口</Label>
          <Input id="model-context" inputMode="numeric" value={context} disabled={saving} onChange={event => setContext(event.target.value)} />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="model-output">输出上限</Label>
          <Input id="model-output" inputMode="numeric" value={output} disabled={saving} onChange={event => setOutput(event.target.value)} />
        </div>
      </div>
      <div className="flex items-center justify-between gap-4 rounded-lg border border-border-theme px-3 py-3">
        <div className="grid gap-1">
          <Label htmlFor="model-use-full-context">使用完整上下文</Label>
          <p className="text-xs text-text-secondary">
            当前有效窗口 {effectiveContextWindow.toLocaleString()}。启用后使用模型窗口 {protocolContextWindow.toLocaleString()}。
          </p>
        </div>
        <Switch id="model-use-full-context" checked={useFullContext} disabled={saving}
          aria-label="使用完整上下文窗口"
          onCheckedChange={setUseFullContext} />
      </div>
      <div className="flex flex-col gap-2">
        <Label htmlFor="model-reasoning-mode">思考强度</Label>
        <Select value={mode} onValueChange={value => setMode(value as ReasoningMode)}>
          <SelectTrigger id="model-reasoning-mode" disabled={saving}><SelectValue placeholder={MODE_LABEL[mode]} /></SelectTrigger>
          <SelectContent>
            {Object.entries(MODE_LABEL).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}
          </SelectContent>
        </Select>
      </div>
      {mode !== "disabled" && <div className="flex flex-col gap-2">
        <Label>参数格式</Label>
        <Select value={format} onValueChange={value => setFormat(value as typeof format)}>
          <SelectTrigger disabled={saving}><SelectValue placeholder={FORMAT_LABEL[format]} /></SelectTrigger>
          <SelectContent>{Object.entries(FORMAT_LABEL).map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
        </Select>
      </div>}
      <div className="flex items-start gap-2">
        <Checkbox id="model-inline-thinking-tags" checked={inlineThinkingTags} disabled={saving}
          onCheckedChange={checked => setInlineThinkingTags(checked === true)} />
        <div className="grid gap-1">
          <Label htmlFor="model-inline-thinking-tags">从正文中的 &lt;thinking&gt; 标签提取思考内容</Label>
          <p className="text-xs text-text-secondary">仅适用于 Chat Completions 返回 &lt;thinking&gt;…&lt;/thinking&gt; 标签的模型</p>
        </div>
      </div>
      {mode === "custom" && <fieldset className="space-y-2" disabled={saving}>
        <legend className="mb-2 text-sm font-medium">档位 / API 参数值</legend>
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
            <Input id={`model-wire-${level}`} aria-label={`${level} API 参数值`} value={efforts[level] ?? ""}
              placeholder={level === "off" ? "省略参数" : level} disabled={saving || !enabled}
              onChange={event => setEfforts(current => ({ ...current,
                [level]: level === "off" && !event.target.value.trim() ? null : event.target.value.trim(),
              }))} />
          </div>;
        })}
      </fieldset>}
      {mode !== "disabled" && <div className="flex flex-col gap-2">
        <Label htmlFor="model-reasoning-default">默认档位</Label>
        <Select value={defaultEffort} onValueChange={value => setDefaultEffort(value as typeof defaultEffort)}>
          <SelectTrigger id="model-reasoning-default" disabled={saving}>
            <SelectValue placeholder={defaultEffort === "model_default" ? "模型默认" : LEVEL_LABEL[defaultEffort]} />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="model_default">模型默认</SelectItem>
            {HARNESS_THINKING_LEVELS.filter(level => offeredEfforts && Object.prototype.hasOwnProperty.call(offeredEfforts, level))
              .map(level => <SelectItem key={level} value={level}>{LEVEL_LABEL[level]} · {level}</SelectItem>)}
          </SelectContent>
        </Select>
      </div>}
      <div className="flex justify-end gap-2">
        <Button variant="outline" onClick={onCancel} disabled={saving}>取消</Button>
        <Button type="submit" disabled={saving}>{saving ? "保存中" : "保存"}</Button>
      </div>
    </form>
  );
}
