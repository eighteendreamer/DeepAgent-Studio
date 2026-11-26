import { useEffect, useRef, useState } from "react";
import { ArrowUpRight, Check, ChevronDown, Eye, EyeOff } from "lucide-react";
import { isTauri } from "../api";
import { HARNESS_PROTOCOLS, saveHarnessProvider, type HarnessProviderInput, type HarnessProviderView } from "../harnessModelsApi";
import { BottomSheet } from "./arc/bottom-sheet/bottom-sheet";
import { DropdownMenu } from "./arc/dropdown-menu/dropdown-menu";
import { Input } from "./arc/input/input";
import { Button } from "./arc/button/button";
import { message } from "./message";

const PROTOCOL_OPTIONS = [
  { value: "responses", label: "Responses" },
  { value: "chat_completions", label: "Chat Completions" },
  { value: "messages", label: "Messages (Anthropic)" },
];

export function providerDraft(provider?: HarnessProviderView): HarnessProviderInput {
  return {
    id: provider?.id ?? null,
    channel: provider?.channel ?? "",
    logo: provider?.logo ?? "",
    websiteUrl: provider?.websiteUrl ?? "",
    modelUrl: provider?.modelUrl ?? "",
    protocol: provider?.protocol ?? "chat_completions",
    balanceKind: provider?.balanceKind ?? "auto",
    enabled: true,
    apiKey: null,
  };
}

// Local form validation; the backend remains responsible for saving and authenticating.
export function validateProviderDraft(draft: HarnessProviderInput): string {
  if (!draft.channel.trim()) return "请输入供应商名称。";
  if (!HARNESS_PROTOCOLS.includes(draft.protocol)) return "请选择支持的协议。";
  try {
    const url = new URL(draft.modelUrl.trim());
    if (!["https:", "http:"].includes(url.protocol) || !url.hostname || url.username || url.password || url.search || url.hash) {
      return "请填写不含凭据、查询参数或片段的 HTTP(S) API 地址。";
    }
  } catch {
    return "请输入完整的 API 地址，例如 https://api.example.com/v1。";
  }
  return "";
}

interface Props {
  providers: HarnessProviderView[];
  selectedId: string;
  apiKey: string;
  disabled: boolean;
  onApplied: (provider: HarnessProviderView, apiKey: string) => void;
}

export function OnboardingProviderSheet({ providers, selectedId, apiKey, disabled, onApplied }: Props) {
  const [open, setOpen] = useState(false);
  const [choice, setChoice] = useState(selectedId || "custom");
  const [draft, setDraft] = useState(() => providerDraft(providers.find(item => item.id === selectedId)));
  const [draftKey, setDraftKey] = useState("");
  const [keyVisible, setKeyVisible] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const pending = useRef(false);
  const mounted = useRef(true);
  useEffect(() => { mounted.current = true; return () => { mounted.current = false; }; }, []);
  useEffect(() => { if (!open) { setDraftKey(""); setKeyVisible(false); } }, [open]);
  const selected = providers.find(item => item.id === selectedId);

  function reportError(text: string) {
    setError(text);
    message.error(text);
  }

  function changeOpen(next: boolean) {
    if (pending.current) return;
    if (next) {
      setChoice(selectedId || "custom");
      setDraft(providerDraft(selected));
      setDraftKey(apiKey);
      setKeyVisible(false);
      setError("");
    }
    setOpen(next);
  }

  async function apply() {
    if (pending.current) return;
    const validation = validateProviderDraft(draft);
    if (validation) { reportError(validation); return; }
    const key = draftKey.trim();
    if (!key) { reportError("请输入 API Key。"); return; }
    const existing = providers.find(item => item.id === draft.id);
    const input = { ...draft, channel: draft.channel.trim(), modelUrl: draft.modelUrl.trim(), apiKey: null };
    if (existing && existing.channel === input.channel && existing.modelUrl === input.modelUrl && existing.protocol === input.protocol) {
      setOpen(false);
      onApplied(existing, key);
      return;
    }
    if (!isTauri()) { reportError("请在桌面客户端保存供应商配置。"); return; }
    pending.current = true;
    setSaving(true);
    setError("");
    try {
      const saved = await saveHarnessProvider(input);
      if (!mounted.current) return;
      setOpen(false);
      onApplied(saved, key);
    } catch {
      // Do not surface raw provider errors: URLs and credentials may be embedded in them.
      if (mounted.current) reportError("配置保存失败，请检查设置后重试。");
    } finally {
      pending.current = false;
      if (mounted.current) setSaving(false);
    }
  }

  return <BottomSheet
    open={open} onOpenChange={changeOpen} title="API 连接设置" description="选择供应商，配置连接方式。" closeLabel="关闭配置面板"
    detents={[0.78, 0.94]} initialDetent={1} className="onboarding-arc onboarding-provider-sheet"
    trigger={<Button variant="ghost" animateLabel={false} className="onboarding-provider-link" disabled={disabled} title={selected?.channel ?? "选择供应商"}>
      <span>{selected?.channel ?? "选择供应商"}</span><ChevronDown size={13} aria-hidden="true" />
    </Button>}
  >
    <form className="onboarding-provider-form" onSubmit={event => { event.preventDefault(); void apply(); }} aria-busy={saving}>
      <fieldset disabled={saving}>
        <div className="onboarding-provider-row">
          <div className="onboarding-menu-field"><span>供应商</span><DropdownMenu ariaLabel="供应商" className="onboarding-field-trigger" popupClassName="onboarding-arc onboarding-field-menu" disabled={saving}
            label={choice === "custom" ? "自定义供应商" : providers.find(item => item.id === choice)?.channel ?? "选择供应商"}
            items={[...providers.map(item => ({ value: item.id, label: item.channel })), { value: "custom", label: "自定义供应商" }].map(item => ({
              label: item.label, icon: <Check size={14} style={{ visibility: choice === item.value ? "visible" : "hidden" }} aria-hidden="true" />,
              onSelect: () => { if (item.value === choice) return; setChoice(item.value); setDraft(providerDraft(providers.find(provider => provider.id === item.value))); setDraftKey(item.value === selectedId ? apiKey : ""); setKeyVisible(false); setError(""); },
            }))} /></div>
          <div className="onboarding-menu-field"><span>协议</span><DropdownMenu ariaLabel="协议" className="onboarding-field-trigger" popupClassName="onboarding-arc onboarding-field-menu" disabled={saving}
            label={PROTOCOL_OPTIONS.find(item => item.value === draft.protocol)?.label ?? "选择协议"}
            items={PROTOCOL_OPTIONS.map(item => ({
              label: item.label, icon: <Check size={14} style={{ visibility: draft.protocol === item.value ? "visible" : "hidden" }} aria-hidden="true" />,
              onSelect: () => { const supported = HARNESS_PROTOCOLS.find(value => value === item.value); if (!supported || supported === draft.protocol) return; setDraft(value => ({ ...value, protocol: supported })); setDraftKey(""); setKeyVisible(false); setError(""); },
            }))} /></div>
        </div>
        <Input label="名称" value={draft.channel} autoComplete="off" maxLength={80} placeholder="例如：我的模型服务" onChange={event => { setDraft(value => ({ ...value, channel: event.target.value })); setError(""); }} />
        <Input label="API 地址" value={draft.modelUrl} autoComplete="off" spellCheck={false} placeholder="https://api.example.com/v1" onChange={event => { setDraft(value => ({ ...value, modelUrl: event.target.value })); setDraftKey(""); setKeyVisible(false); setError(""); }} />
        <div className="onboarding-provider-key">
          <Input id="onboarding-provider-key" label="API Key" type={keyVisible ? "text" : "password"} value={draftKey} autoComplete="new-password" spellCheck={false} autoCapitalize="none" placeholder="sk-..." aria-invalid={!!error && !draftKey.trim()} onChange={event => { setDraftKey(event.target.value); setError(""); }} />
          <Button type="button" variant="ghost" aria-label={keyVisible ? "隐藏配置密钥" : "显示配置密钥"} aria-pressed={keyVisible} onClick={() => setKeyVisible(value => !value)}>
            {keyVisible ? <EyeOff size={16} aria-hidden="true" /> : <Eye size={16} aria-hidden="true" />}
          </Button>
        </div>
      </fieldset>
      <div className="onboarding-provider-footer">
        <Button type="button" variant="ghost" disabled={saving} onClick={() => changeOpen(false)}>取消</Button>
        <Button type="submit" loading={saving}>确认配置<ArrowUpRight size={15} aria-hidden="true" /></Button>
      </div>
    </form>
  </BottomSheet>;
}
