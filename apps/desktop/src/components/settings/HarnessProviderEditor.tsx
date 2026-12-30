import { useTranslation } from "react-i18next";
import { useRef, useState, type FormEvent } from "react";
import { Eye, EyeOff, ImagePlus, Upload } from "lucide-react";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { ProviderLogo } from "./ProviderLogo";
import {
  HARNESS_BALANCE_KINDS, HARNESS_PROTOCOLS,
  type HarnessBalanceKind, type HarnessProtocol, type HarnessProviderInput, type HarnessProviderView,
} from "../../harnessModelsApi";

export const PROTOCOL_LABEL: Record<HarnessProtocol, string> = {
  responses: "Responses", chat_completions: "Chat Completions", messages: "Messages (Anthropic)",
};

type Props = {
  provider: HarnessProviderView | null;
  onSave: (input: HarnessProviderInput) => Promise<void>;
  onCancel: () => void;
};

export function HarnessProviderEditor({ provider, onSave, onCancel }: Props) {
  const { t } = useTranslation();
  const BALANCE_LABEL: Record<HarnessBalanceKind, string> = {
    auto: t("settings.modelEditor.detect"), none: t("settings.modelEditor.none"), official: t("settings.modelEditor.official"), new_api: "New API", sub2api: "sub2api",
  };
  const [draft, setDraft] = useState<HarnessProviderInput>(() => ({
    id: provider?.id ?? null, channel: provider?.channel ?? "", logo: provider?.logo ?? "",
    websiteUrl: provider?.websiteUrl ?? "", modelUrl: provider?.modelUrl ?? "",
    protocol: provider?.protocol ?? "chat_completions", balanceKind: provider?.balanceKind ?? "auto",
    enabled: provider?.enabled ?? true, apiKey: null,
  }));
  const [saving, setSaving] = useState(false);
  const [showKey, setShowKey] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const update = <K extends keyof HarnessProviderInput>(key: K, value: HarnessProviderInput[K]) =>
    setDraft(current => ({ ...current, [key]: value }));

  const upload = async (file: File | undefined) => {
    if (!file) return;
    setError(null);
    if (!["image/png", "image/jpeg", "image/webp", "image/gif"].includes(file.type) || file.size > 1_048_576) {
      setError(t("settings.modelEditor.imageSize"));
      return;
    }
    setUploading(true);
    try {
      const logo = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => typeof reader.result === "string" ? resolve(reader.result) : reject(new Error(t("settings.modelEditor.imageRead")));
        reader.onerror = () => reject(new Error(t("settings.modelEditor.imageRead")));
        reader.readAsDataURL(file);
      });
      await new Promise<void>((resolve, reject) => {
        const image = new Image();
        image.onload = () => resolve();
        image.onerror = () => reject(new Error(t("settings.modelEditor.imageDecode")));
        image.src = logo;
      });
      update("logo", logo);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setUploading(false);
    }
  };

  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (saving || uploading) return;
    setSaving(true);
    setError(null);
    try {
      await onSave({ ...draft, channel: draft.channel.trim(), modelUrl: draft.modelUrl.trim(),
        websiteUrl: draft.websiteUrl.trim(), apiKey: draft.apiKey?.trim() || null });
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setSaving(false);
    }
  };

  return (
    <form onSubmit={save} className="flex min-h-0 flex-col">
      <div className="space-y-5 overflow-y-auto px-6 pb-6">
        {error && <div role="alert" className="rounded-lg bg-red-50 px-3 py-2 text-sm text-red-700">{error}</div>}
        <div className="flex items-end gap-4">
          <div className="flex shrink-0 flex-col gap-2">
            <Label>{t("settings.modelEditor.logo")}</Label>
            <Button variant="ghost" aria-label={t("settings.modelEditor.uploadLogo")} disabled={saving || uploading}
              className="group relative size-[76px] rounded-2xl p-0" onClick={() => fileInput.current?.click()}>
              {draft.logo
                ? <ProviderLogo logo={draft.logo} name={draft.channel} className="size-full rounded-2xl" />
                : <span className="flex size-full flex-col items-center justify-center gap-1 rounded-[14px] border border-dashed border-border-theme text-xs text-[color:var(--theme-accent)]">
                    <ImagePlus size={18} strokeWidth={1.8} aria-hidden />{t("settings.modelEditor.upload")}
                  </span>}
              <span className="absolute inset-0 flex items-center justify-center rounded-2xl bg-black/40 text-white opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100"><Upload className="size-5" /></span>
            </Button>
            <input ref={fileInput} type="file" accept="image/png,image/jpeg,image/webp,image/gif" className="hidden" aria-label={t("settings.modelEditor.logoFile")}
              onChange={event => { const file = event.target.files?.[0]; event.target.value = ""; void upload(file); }} />
          </div>
          <div className="flex min-w-0 flex-1 flex-col gap-2 pb-0.5">
            <Label htmlFor="harness-channel">{t("settings.modelEditor.provider")}</Label>
            <Input id="harness-channel" required value={draft.channel} disabled={saving} onChange={event => update("channel", event.target.value)} placeholder={t("settings.modelEditor.example")} />
          </div>
        </div>
        <div className="flex flex-col gap-2">
          <Label htmlFor="harness-url">{t("settings.modelEditor.url")}</Label>
          <Input id="harness-url" type="url" required value={draft.modelUrl} disabled={saving} onChange={event => update("modelUrl", event.target.value)} placeholder="https://api.example.com/v1" />
        </div>
        <div className="grid grid-cols-2 gap-3 max-sm:grid-cols-1">
          <div className="flex flex-col gap-2">
            <Label htmlFor="harness-protocol">{t("settings.modelEditor.protocol")}</Label>
            <Select value={draft.protocol} onValueChange={value => update("protocol", value as HarnessProtocol)}>
              <SelectTrigger className="bg-hover-bg" id="harness-protocol" disabled={saving}><SelectValue placeholder={PROTOCOL_LABEL[draft.protocol]} /></SelectTrigger>
              <SelectContent>{HARNESS_PROTOCOLS.map(value => <SelectItem key={value} value={value}>{PROTOCOL_LABEL[value]}</SelectItem>)}</SelectContent>
            </Select>
          </div>
          <div className="flex flex-col gap-2">
            <Label htmlFor="harness-balance">{t("settings.modelEditor.balance")}</Label>
            <Select value={draft.balanceKind} onValueChange={value => update("balanceKind", value as HarnessBalanceKind)}>
              <SelectTrigger className="bg-hover-bg" id="harness-balance" disabled={saving}><SelectValue placeholder={BALANCE_LABEL[draft.balanceKind]} /></SelectTrigger>
              <SelectContent>{HARNESS_BALANCE_KINDS.map(value => <SelectItem key={value} value={value}>{BALANCE_LABEL[value]}</SelectItem>)}</SelectContent>
            </Select>
          </div>
        </div>
        <div className="flex flex-col gap-2">
          <Label htmlFor="harness-key">API Key</Label>
          <div className="relative">
            <Input id="harness-key" className="pr-11" type={showKey ? "text" : "password"} autoComplete="new-password" value={draft.apiKey ?? ""} disabled={saving}
              onChange={event => update("apiKey", event.target.value)} placeholder={provider?.hasApiKey ? t("settings.modelEditor.keepKey") : t("settings.modelEditor.inputKey")} />
            <Button size="icon" variant="ghost" disabled={saving} className="absolute inset-y-0 right-1 my-auto"
              aria-label={showKey ? t("settings.modelEditor.hideKey") : t("settings.modelEditor.showKey")} onClick={() => setShowKey(value => !value)}>
              {showKey ? <EyeOff size={16} /> : <Eye size={16} />}
            </Button>
          </div>
        </div>
        <div className="flex flex-col gap-2">
          <Label htmlFor="harness-website">{t("settings.modelEditor.website")}</Label>
          <Input id="harness-website" type="url" value={draft.websiteUrl} disabled={saving} onChange={event => update("websiteUrl", event.target.value)} placeholder="https://example.com" />
        </div>
        <Label className="flex items-center gap-2" htmlFor="harness-enabled">
          <Checkbox id="harness-enabled" checked={draft.enabled} disabled={saving} onCheckedChange={checked => update("enabled", checked === true)} />{t("settings.modelEditor.enableProvider")}
        </Label>
      </div>
      <div className="flex justify-end gap-2 px-6 pb-6">
        <Button variant="ghost" disabled={saving || uploading} onClick={onCancel}>{t("settings.modelEditor.cancel")}</Button>
        <Button type="submit" disabled={saving || uploading || !draft.channel.trim() || !draft.modelUrl.trim()}>{saving ? t("settings.modelEditor.saving") : t("settings.modelEditor.save")}</Button>
      </div>
    </form>
  );
}
