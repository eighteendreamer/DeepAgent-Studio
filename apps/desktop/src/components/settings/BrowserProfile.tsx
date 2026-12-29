import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { Puzzle, Trash2 } from "lucide-react";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from "../shadcn/dialog";
import { ToggleSwitch } from "../ui/ToggleSwitch";

type Extension = { id: string; name: string; enabled: boolean };
type Profile = { version: string; password_autosave?: boolean; autofill?: boolean; extensions: Extension[] | null };
type Request = { action: "read" } | { action: "password_autosave" | "autofill"; enabled: boolean }
  | { action: "install"; english: boolean } | { action: "toggle"; id: string; enabled: boolean }
  | { action: "remove"; id: string };

export function BrowserProfile() {
  const { t, i18n } = useTranslation();
  const label = (key: string) => t("settings.browser." + key);
  const [profile, setProfile] = useState<Profile | null>(null);
  const [remove, setRemove] = useState<Extension | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const native = "__TAURI_INTERNALS__" in window;
  const read = (request: Request) => invoke<Profile | null>("browser_profile", { request });
  useEffect(() => {
    if (!native) return;
    let active = true;
    read({ action: "read" }).then(value => { if (active) setProfile(value); })
      .catch(reason => { if (active) setError(String(reason)); });
    return () => { active = false; };
  }, [native]);

  async function apply(request: Request) {
    if (busy) return;
    setBusy(true);
    setError("");
    try { setProfile(await read(request)); }
    catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  }
  const row = "flex min-h-14 items-center justify-between gap-4 py-3";
  return <section className="mt-5 text-sm">
    <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
      <h2 className="preference-heading mb-3">{label("profileTitle")}</h2>
      {profile && <span className="text-xs text-text-secondary">WebView2 {profile.version}</span>}
    </div>
    <fieldset disabled={busy} aria-busy={busy} className="preference-card preference-save-group">
      {(["password_autosave", "autofill"] as const).map(action =>
        <div className={row} key={action}>
          <div>{label(action)}<p className="mt-1 text-xs text-text-secondary">
            {label(profile?.[action] == null ? "profileUnavailable" : action + "Hint")}
          </p></div>
          <ToggleSwitch aria-label={label(action)} checked={!!profile?.[action]} disabled={profile?.[action] == null}
            onChange={() => void apply({ action, enabled: !profile?.[action] })} />
        </div>)}
      <div className={row + " flex-wrap"}>
        <div className="min-w-[12rem] flex-1">{label("extensions")}
          <p className="mt-1 text-xs text-text-secondary">{label(profile?.extensions ? "extensionsHint" : "profileUnavailable")}</p>
        </div>
        <Button variant="secondary" size="sm" disabled={!profile?.extensions}
          onClick={() => void apply({ action: "install", english: !i18n.language.startsWith("zh") })}>
          <Puzzle size={15} />{label("installExtension")}
        </Button>
      </div>
      {profile?.extensions?.map(item => <div key={item.id} className={row}>
        <div className="min-w-0 flex-1 break-all">{item.name}<p className="text-xs text-text-secondary">{item.id}</p></div>
        <ToggleSwitch aria-label={item.name} checked={item.enabled}
          onChange={() => void apply({ action: "toggle", id: item.id, enabled: !item.enabled })} />
        <Button variant="ghost" size="icon" aria-label={label("remove") + " " + item.name}
          onClick={() => setRemove(item)}><Trash2 size={16} /></Button>
      </div>)}
    </fieldset>
    {error && <div role="alert" className="flex items-center gap-3 break-all text-xs text-destructive">
      {error}<Button size="sm" variant="secondary" disabled={busy} onClick={() => void apply({action:"read"})}>{label("reload")}</Button>
    </div>}
    <Dialog open={!!remove} onOpenChange={open => { if (!open) setRemove(null); }}>
      <DialogContent className="max-w-md p-6" aria-labelledby="browser-extension-remove">
        <DialogTitle id="browser-extension-remove">{label("removeExtension")}</DialogTitle>
        <DialogDescription className="break-all">{remove?.name} · {remove?.id}</DialogDescription>
        <DialogFooter className="flex-wrap px-0 pb-0">
          <Button variant="secondary" onClick={() => setRemove(null)}>{label("cancel")}</Button>
          <Button onClick={() => { if (remove) void apply({action:"remove", id:remove.id}); setRemove(null); }}>{label("remove")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </section>;
}
