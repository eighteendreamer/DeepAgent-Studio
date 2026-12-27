import { useTranslation } from "react-i18next";
import { useEffect, useRef, useState } from "react";
import { ArrowUpRight, Check, ChevronDown, Eye, EyeOff, X } from "lucide-react";
import { Dialog } from "radix-ui";
import { isTauri } from "../api";
import { HARNESS_PROTOCOLS, saveHarnessProvider, type HarnessProviderInput, type HarnessProviderView } from "../harnessModelsApi";
import { DropdownMenu } from "./arc/dropdown-menu/dropdown-menu";
import { Input } from "./arc/input/input";
import { Button } from "./arc/button/button";
import { ProviderLogo } from "./settings/ProviderLogo";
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
  if (!draft.channel.trim()) return "onboarding.requiredName";
  if (!HARNESS_PROTOCOLS.includes(draft.protocol)) return "onboarding.requiredProtocol";
  try {
    const url = new URL(draft.modelUrl.trim());
    if (!["https:", "http:"].includes(url.protocol) || !url.hostname || url.username || url.password || url.search || url.hash) {
      return "onboarding.invalidUrl";
    }
  } catch {
    return "onboarding.requiredUrl";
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
  const { t } = useTranslation();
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
    if (validation) { reportError(t(validation)); return; }
    const key = draftKey.trim();
    if (!key) { reportError(t("onboarding.requiredKey")); return; }
    const existing = providers.find(item => item.id === draft.id);
    const input = { ...draft, channel: draft.channel.trim(), modelUrl: draft.modelUrl.trim(), apiKey: null };
    if (existing && existing.channel === input.channel && existing.modelUrl === input.modelUrl && existing.protocol === input.protocol) {
      setOpen(false);
      onApplied(existing, key);
      return;
    }
    if (!isTauri()) { reportError(t("onboarding.desktopSave")); return; }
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
      if (mounted.current) reportError(t("onboarding.providerFailed"));
    } finally {
      pending.current = false;
      if (mounted.current) setSaving(false);
    }
  }

  const form = (
    <form className="onboarding-provider-form" onSubmit={event => { event.preventDefault(); void apply(); }} aria-busy={saving}>
      <fieldset disabled={saving}>
        <div className="onboarding-provider-row">
          <div className="onboarding-menu-field"><span>{t("onboarding.provider")}</span><DropdownMenu ariaLabel={t("onboarding.provider")} className="onboarding-field-trigger" popupClassName="onboarding-arc onboarding-field-menu" disabled={saving}
            label={choice === "custom" ? t("onboarding.custom") : providers.find(item => item.id === choice)?.channel ?? t("onboarding.selectProvider")}
            items={[...providers.map(item => ({ value: item.id, label: item.channel })), { value: "custom", label: t("onboarding.custom") }].map(item => ({
              label: item.label, icon: <Check size={16} style={{ visibility: choice === item.value ? "visible" : "hidden" }} aria-hidden="true" />,
              onSelect: () => { if (item.value === choice) return; setChoice(item.value); setDraft(providerDraft(providers.find(provider => provider.id === item.value))); setDraftKey(item.value === selectedId ? apiKey : ""); setKeyVisible(false); setError(""); },
            }))} /></div>
          <div className="onboarding-menu-field"><span>{t("onboarding.protocol")}</span><DropdownMenu ariaLabel={t("onboarding.protocol")} className="onboarding-field-trigger" popupClassName="onboarding-arc onboarding-field-menu" disabled={saving}
            label={PROTOCOL_OPTIONS.find(item => item.value === draft.protocol)?.label ?? t("onboarding.selectProtocol")}
            items={PROTOCOL_OPTIONS.map(item => ({
              label: item.label, icon: <Check size={16} style={{ visibility: draft.protocol === item.value ? "visible" : "hidden" }} aria-hidden="true" />,
              onSelect: () => { const supported = HARNESS_PROTOCOLS.find(value => value === item.value); if (!supported || supported === draft.protocol) return; setDraft(value => ({ ...value, protocol: supported })); setDraftKey(""); setKeyVisible(false); setError(""); },
            }))} /></div>
        </div>
        <Input label={t("onboarding.name")} value={draft.channel} autoComplete="off" maxLength={80} placeholder={t("onboarding.example")} onChange={event => { setDraft(value => ({ ...value, channel: event.target.value })); setError(""); }} />
        <Input label={t("onboarding.address")} value={draft.modelUrl} autoComplete="off" spellCheck={false} placeholder="https://api.example.com/v1" onChange={event => { setDraft(value => ({ ...value, modelUrl: event.target.value })); setDraftKey(""); setKeyVisible(false); setError(""); }} />
        <div className="onboarding-provider-key">
          <Input id="onboarding-provider-key" label="API Key" type={keyVisible ? "text" : "password"} value={draftKey} autoComplete="new-password" spellCheck={false} autoCapitalize="none" placeholder="sk-..." aria-invalid={!!error && !draftKey.trim()} onChange={event => { setDraftKey(event.target.value); setError(""); }} />
          <Button type="button" variant="ghost" animateLabel={false} className="ui-icon-button" aria-label={keyVisible ? t("onboarding.hideProviderKey") : t("onboarding.showProviderKey")} aria-pressed={keyVisible} onClick={() => setKeyVisible(value => !value)}>
            {keyVisible ? <EyeOff size={16} aria-hidden="true" /> : <Eye size={16} aria-hidden="true" />}
          </Button>
        </div>
      </fieldset>
      <div className="onboarding-provider-footer">
        <Button type="button" variant="ghost" disabled={saving} onClick={() => changeOpen(false)}>{t("onboarding.cancel")}</Button>
        <Button type="submit" loading={saving}>{t("onboarding.confirm")}<ArrowUpRight size={16} aria-hidden="true" /></Button>
      </div>
    </form>
  );

  return (
    <Dialog.Root open={open} onOpenChange={changeOpen}>
      <Dialog.Trigger asChild>
        <Button variant="secondary" animateLabel={false} className="onboarding-provider-link" disabled={disabled}
          title={t("onboarding.apiSettings")} aria-label={`${t("onboarding.apiSettings")} · ${selected?.channel ?? t("onboarding.selectProvider")}`}>
          {selected && <ProviderLogo logo={selected.logo} name={selected.channel} className="onboarding-provider-logo" />}
          <span className="truncate">{selected?.channel ?? t("onboarding.selectProvider")}</span><ChevronDown size={16} aria-hidden="true" />
        </Button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="onboarding-provider-overlay" />
        <Dialog.Content className="onboarding-arc onboarding-provider-sheet">
          <Dialog.Title>{t("onboarding.apiSettings")}</Dialog.Title>
          <Dialog.Description>{t("onboarding.providerHint")}</Dialog.Description>
          <Dialog.Close asChild>
            <Button variant="ghost" animateLabel={false} className="ui-icon-button onboarding-provider-close" disabled={saving} aria-label={t("onboarding.close")}>
              <X size={16} aria-hidden="true" />
            </Button>
          </Dialog.Close>
          {form}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
