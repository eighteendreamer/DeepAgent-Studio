import { useEffect, useState } from "react";
import { BookOpen, ChevronDown, History, Keyboard, Mic, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { clearDictationHistory, loadDictation, saveDictation, setDictationShortcutCapture, type DictationSettings, type DictationSnapshot } from "../../desktopSettingsApi";
import { message } from "../message";
import { HoverInfo } from "../ui/HoverInfo";
import { Button } from "../shadcn/button";
import { Textarea } from "../shadcn/textarea";
import { Dialog, DialogCloseIcon, DialogContent, DialogHeader, DialogTitle, DialogFooter, DialogDescription } from "../shadcn/dialog";
import { ShortcutKeys, ShortcutRecorder, usePlatform } from "../shadcn/arc/shortcut-recorder";

const iconClass = "grid size-10 shrink-0 place-items-center rounded-xl bg-ui-tint";

export function DictationSettingsSection() {
  const { t, i18n } = useTranslation();
  const platform = usePlatform();
  const [snapshot, setSnapshot] = useState<DictationSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState<"hold" | "toggle" | "dictionary" | null>(null);
  const [shortcut, setShortcut] = useState<string | null>(null);
  const [dictionary, setDictionary] = useState("");
  const [saving, setSaving] = useState(false);
  const [expanded, setExpanded] = useState(false);
  useEffect(() => {
    let live = true;
    let unlisten: (() => void) | undefined;
    const refresh = () => loadDictation().then(value => { if (live) setSnapshot(value); }).catch(e => { if (live) setError(String(e)); });
    void refresh();
    import("@tauri-apps/api/event").then(({ listen }) => listen("dictation://changed", () => void refresh()))
      .then(fn => { if (live) unlisten = fn; else fn(); }).catch(e => { if (live) setError(String(e)); });
    return () => { live = false; unlisten?.(); void setDictationShortcutCapture(false).catch(() => {}); };
  }, []);
  const close = () => {
    setEditing(null);
    void setDictationShortcutCapture(false).catch(e => message.error(String(e)));
  };
  const edit = async (key: "hold" | "toggle" | "dictionary") => {
    if (!snapshot) return;
    try {
      await setDictationShortcutCapture(true);
      setShortcut(key === "dictionary" ? null : snapshot.settings[key]);
      setDictionary(snapshot.settings.dictionary.join("\n"));
      setEditing(key);
    } catch (e) { message.error(String(e)); }
  };
  const save = async () => {
    if (!snapshot || !editing) return;
    const settings: DictationSettings = { ...snapshot.settings };
    if (editing === "dictionary") settings.dictionary = [...new Set(dictionary.split(/\r?\n/).map(word => word.trim()).filter(Boolean))];
    else settings[editing] = shortcut;
    setSaving(true);
    try { setSnapshot(await saveDictation(settings)); close(); }
    catch (e) { message.error(t("settings.general.dictation.saveFailed", { error: String(e) })); }
    finally { setSaving(false); }
  };
  const busy = snapshot?.status.phase === "recording" || snapshot?.status.phase === "transcribing";
  return <section className="mb-12 max-w-[700px]" aria-label={t("settings.general.dictation.title")}>
    <h2 className="mb-4 text-[15px] font-medium">{t("settings.general.dictation.title")}</h2>
    {(error || snapshot?.status.error) && <p role="status" className="mb-3 text-[12px] text-red-600">{error || snapshot?.status.error}</p>}
    {snapshot && !snapshot.supported && <p className="mb-3 text-[12px] text-text-secondary">{t("settings.general.dictation.unsupported")}</p>}
    <div className="preference-card">
      {(["hold", "toggle"] as const).map(key => {
        const Icon = key === "hold" ? Mic : Keyboard;
        return <div key={key} className="flex min-h-[72px] items-center gap-3 py-3">
          <span className={iconClass}><Icon size={18} aria-hidden /></span>
          <div className="min-w-0 flex-1">
            <div className="text-sm font-medium">{t("settings.general.dictation." + key)}</div>
            <div className="mt-1 text-xs text-text-secondary">
              {snapshot?.settings[key] ? <ShortcutKeys shortcut={snapshot.settings[key]!} platform={platform} size="sm" /> : t("settings.general.dictation.off")}
            </div>
          </div>
          <Button size="sm" variant="secondary" className="preference-action"
            title={t("settings.general.dictation." + key + "Desc")}
            disabled={!snapshot?.supported || busy} onClick={() => void edit(key)}>{t("settings.general.dictation.set")}</Button>
        </div>;
      })}
      <div className="flex min-h-[72px] items-center gap-3 py-3">
        <span className={iconClass}><BookOpen size={18} aria-hidden /></span>
        <div className="min-w-0 flex-1">
          <div className="mb-1 text-sm font-medium">{t("settings.general.dictation.dictionary")}</div>
          <div className="text-xs text-text-secondary">{t("settings.general.dictation.dictionaryDesc")}</div>
        </div>
        <Button size="sm" variant="ghost" disabled={!snapshot || busy} onClick={() => void edit("dictionary")}
          aria-label={t("settings.general.dictation.dictionary")}>
          <span className="rounded-full bg-hover-bg px-3 py-1">{t("settings.general.dictation.dictionaryCount", { count: snapshot?.settings.dictionary.length ?? 0 })}</span>
          <ChevronDown size={14} aria-hidden />
        </Button>
      </div>
      <div className="py-3">
        <div className="flex items-center gap-3">
          <span className={iconClass}><History size={18} aria-hidden /></span>
          <HoverInfo content={t("settings.general.dictation.recentDesc")}>
            <span className="min-w-0 flex-1 text-sm font-medium">{t("settings.general.dictation.recent")}</span>
          </HoverInfo>
          {!!snapshot?.history.length && <Button size="sm" variant="secondary" className="preference-action"
            aria-expanded={expanded} onClick={() => setExpanded(value => !value)}>{expanded ? t("settings.general.dictation.collapse") : t("settings.general.dictation.viewHistory")}</Button>}
        </div>
        {expanded && <div className="mt-3 space-y-3">{snapshot?.history.map(record => <div key={record.id} className="rounded-xl bg-ui-tint px-4 py-3"><div className="mb-1 flex items-center justify-between text-[11px] text-text-secondary"><span>{new Date(record.created_at).toLocaleString(i18n.language)} · {record.inserted ? t("settings.general.dictation.sentInput") : t("settings.general.dictation.copyInput")}</span><Button size="sm" variant="ghost" onClick={() => void navigator.clipboard.writeText(record.text).then(() => message.success(t("settings.general.dictation.copied"))).catch(e => message.error(String(e)))}>{t("settings.general.dictation.copy")}</Button></div><p className="max-h-40 overflow-y-auto whitespace-pre-wrap break-words text-[13px]">{record.text}</p></div>)}<Button size="sm" variant="ghost" disabled={busy || saving} onClick={() => { setSaving(true); void clearDictationHistory().then(() => setSnapshot(value => value ? { ...value, history: [] } : value)).catch(e => message.error(String(e))).finally(() => setSaving(false)); }}>{t("settings.general.dictation.clearHistory")}</Button></div>}
      </div>
    </div>
    <Dialog open={editing !== null} onOpenChange={open => { if (!open && !saving) close(); }}>
      <DialogContent className={editing === "dictionary" ? "max-w-[540px]" : "max-w-md"}>
        <DialogHeader className="flex-col gap-3">
          <div className="flex w-full items-center justify-between gap-3">
            <DialogTitle className="text-xl">{editing === "dictionary" ? t("settings.general.dictation.dictionary") : editing === "hold" ? t("settings.general.dictation.holdTitle") : t("settings.general.dictation.toggleTitle")}</DialogTitle>
            <DialogCloseIcon aria-label={t("settings.general.dictation.close")} disabled={saving}><X size={16} /></DialogCloseIcon>
          </div>
          <DialogDescription>{editing === "dictionary" ? t("settings.general.dictation.dictionaryDialogDesc") : t("settings.general.dictation.shortcutDialogDesc")}</DialogDescription>
        </DialogHeader>
        <div className="px-6 py-1">{editing === "dictionary" ? <Textarea aria-label={t("settings.general.dictation.dictionary")} value={dictionary} onChange={event => setDictionary(event.target.value)} className="h-[172px] resize-none rounded-2xl border-transparent bg-ui-tint p-4 text-sm leading-6 shadow-none" /> : <ShortcutRecorder label={t("settings.general.dictation.shortcutLabel")} placeholder={t("settings.general.dictation.shortcutPlaceholder")} platform={platform} value={shortcut} onValueChange={setShortcut} resetValue={null} />}</div>
        <DialogFooter><Button variant="ghost" disabled={saving} onClick={close}>{t("settings.general.dictation.cancel")}</Button><Button disabled={saving} onClick={() => void save()}>{saving ? t("settings.general.dictation.saving") : t("settings.general.dictation.save")}</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  </section>;
}
