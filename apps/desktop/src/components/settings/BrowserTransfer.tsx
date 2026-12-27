import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { WorkspaceBrowserSettings } from "../../api";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from "../shadcn/dialog";
import { exportPreferences, parsePreferences, portableKeys, type Portable, type PortableKey } from "./browserPreferences";

type Policy = WorkspaceBrowserSettings["policy"];
const labels = { web_links: "web_links", local_links: "local_links", show_full_url: "full", ask_destination: "askDestination", selection_only: "selectionOnly" };

export function BrowserTransfer({ policy, busy, save }: {
  policy: Policy; busy: boolean; save: (patch: Portable) => Promise<boolean>;
}) {
  const { t } = useTranslation();
  const label = (key: string) => t("settings.browser." + key);
  const format = (value: string | boolean) => label(typeof value === "boolean" ? (value ? "on" : "off") : value);
  const file = useRef<HTMLInputElement>(null);
  const [preview, setPreview] = useState<{ prefs: Portable; revision: number } | null>(null);
  const [selected, setSelected] = useState<PortableKey[]>([]);
  const [result, setResult] = useState("");
  async function load(source: File) {
    try {
      if (source.size > 16384) throw Error();
      const prefs = parsePreferences(await source.text());
      setSelected(portableKeys.filter(key => prefs[key] !== undefined && prefs[key] !== policy[key]));
      setPreview({ prefs, revision: policy.revision });
      setResult("");
    } catch { setResult(label("invalidPreferences")); }
  }
  async function apply() {
    if (!preview || preview.revision !== policy.revision) return;
    if (await save(Object.fromEntries(selected.map(key => [key, preview.prefs[key]])))) {
      setResult(t("settings.browser.imported", { count: selected.length }));
      setPreview(null);
    }
  }
  return <section className="mt-5 rounded-xl border border-border-theme p-5 text-sm">
    <div className="flex flex-wrap items-center gap-2">
      <div className="min-w-[12rem] flex-1">{label("transfer")}
        <p className="mt-1 text-xs text-text-secondary">{label("transferHint")}</p>
      </div>
      <input ref={file} hidden type="file" accept=".json" aria-label={label("importPreferences")}
        onChange={event => {
          const source = event.target.files?.[0];
          event.target.value = "";
          if (source) void load(source);
        }} />
      <Button size="sm" variant="secondary" disabled={busy} onClick={() => file.current?.click()}>{label("importPreferences")}</Button>
      <Button size="sm" variant="secondary" disabled={busy} onClick={() => {
        const link = document.createElement("a");
        link.href = URL.createObjectURL(new Blob([exportPreferences(policy)], { type: "application/json" }));
        link.download = "deepagent-browser.json";
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 10000);
      }}>{label("exportPreferences")}</Button>
    </div>
    {result && <p role="status" className="mt-2 text-xs text-text-secondary">{result}</p>}
    <Dialog open={!!preview} onOpenChange={open => { if (!open && !busy) setPreview(null); }}>
      <DialogContent className="max-w-lg gap-3 overflow-y-auto p-6" aria-labelledby="browser-import-title">
        <DialogTitle id="browser-import-title">{label("importPreferences")}</DialogTitle>
        <DialogDescription>{label("previewHint")}</DialogDescription>
        {preview && portableKeys.map(key => {
          const value = preview.prefs[key];
          if (value === undefined) return null;
          return <label key={key} className="flex flex-wrap items-center gap-2 text-sm">
            <input type="checkbox" disabled={busy || value === policy[key]} checked={selected.includes(key)}
              onChange={e => setSelected(e.target.checked ? [...selected, key] : selected.filter(k => k !== key))} />
            <span className="min-w-32 flex-1">{label(labels[key])}</span>
            <span className="text-xs text-text-secondary">{format(policy[key])} → {format(value)}</span>
          </label>;
        })}
        {preview && preview.revision !== policy.revision && <p role="alert">{label("conflict")}</p>}
        <DialogFooter className="flex-wrap p-0 pt-1">
          <Button variant="secondary" disabled={busy} onClick={() => setPreview(null)}>{label("cancel")}</Button>
          <Button disabled={busy || !selected.length || preview?.revision !== policy.revision} onClick={() => void apply()}>{label("applySelected")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </section>;
}
