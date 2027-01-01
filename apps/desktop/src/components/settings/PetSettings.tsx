import { useContext, useEffect, useId, useRef, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Check, Download, MessageCircle, Plus, RotateCcw } from "lucide-react";
import { Button } from "../shadcn/button";
import { Switch } from "../shadcn/switch";
import { Input } from "../shadcn/input";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "../shadcn/popover";
import { cn } from "../shadcn/utils";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";
import { downloadPetCharacter, getPet, getPetPreferences, isPetAwake, listenPet, nativePet, petAsset, preparePetAssets, resetPet, updatePet,
  type PetSnapshot, type Preferences } from "../../pet/api";
import "./SettingsSurface.css";
import { PetPreview, petDisplayName } from "../../pet/PetPreview";
import { createPetPreferenceQueue, type PetPreferenceEdit } from "../../pet/preferences";
import { message } from "../message";

export function PetSettings({ onCreatePet }: { onCreatePet?: () => void }) {
  const { t } = useTranslation();
  const visible = useContext(SurfaceVisibility);
  const [snapshot, setSnapshot] = useState<PetSnapshot>();
  const [error, setError] = useState("");
  const [customize, setCustomize] = useState(false);
  const [size, setSize] = useState("");
  const [load, setLoad] = useState(0);
  const [download, setDownload] = useState<{ id: string; percent: number }>();
  const selection = useRef(0);
  const mounted = useRef(true);
  const [preferences] = useState(() => createPetPreferenceQueue({
    write: updatePet,
    read: getPetPreferences,
    publish: value => { if (mounted.current) setSnapshot(current => current && { ...current, preferences: value }); },
    onError: reason => { if (mounted.current) setError(String(reason)); },
  }));
  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => {
    if (!nativePet || !visible) return;
    let active = true;
    let latest: Preferences | undefined;
    const listener = listenPet<Preferences>("preferences", value => {
      latest = value;
      if (active) preferences.receive(value);
    });
    const catalogListener = listenPet("catalog", () => { if (active) setLoad(n => n + 1); });
    void listener.then(async () => {
      if (!active) return;
      const value = await getPet();
      if (active) {
        preferences.receive(latest ?? value.preferences);
        setSnapshot({ ...value, preferences: preferences.current()! });
        if (value.assetsReady === false) {
          await preparePetAssets();
          if (active) setSnapshot(current => current && { ...current, assetsReady: true });
        }
      }
    }).catch(reason => { if (active) setError(String(reason)); });
    return () => { active = false; void listener.then(unlisten => unlisten(), () => undefined); void catalogListener.then(unlisten => unlisten(), () => undefined); };
  }, [load, visible, preferences]);

  useEffect(() => { if (!visible) setCustomize(false); }, [visible]);

  const run = async (task: () => Promise<unknown>) => {
    setError("");
    try { await task(); return true; }
    catch (reason) { setError(String(reason)); return false; }
  };
  const change = (edit: PetPreferenceEdit) => { setError(""); return preferences.update(edit); };
  const select = async (id: string, installed: boolean) => {
    const intent = ++selection.current;
    setError("");
    if (!installed) {
      setDownload({ id, percent: 0 });
      const listener = listenPet<[string, number]>("download", ([key, percent]) => {
        if (key === id) setDownload({ id, percent });
      });
      try {
        await listener;
        await downloadPetCharacter(id);
      } catch (reason) {
        message.error(t("desktopPet.downloadFailed", { error: String(reason) }));
        return;
      } finally {
        void listener.then(unlisten => unlisten(), () => undefined);
        setDownload(undefined);
      }
    }
    if (mounted.current && selection.current === intent) await change({ characterId: id });
  };
  const prefs = snapshot?.preferences;
  const pet = snapshot?.catalog.characters.find(item => item.id === prefs?.characterId);
  const missingPacks = new Set(snapshot?.missingPacks ?? []);
  const awake = isPetAwake(prefs);
  const rangeId = useId();
  const pixels = Number(size);
  const validSize = snapshot && /^[0-9]+$/.test(size) && pixels >= snapshot.sizeMin && pixels <= snapshot.sizeMax;
  const saveSize = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!validSize) return;
    if (await change({ size: pixels })) setCustomize(false);
  };

  return (
    <section className="pet-preferences text-text-base">
      <div className="preference-heading-row mb-5">
        <div>
          <h1 className="mb-1.5 text-2xl font-semibold">{t("settings.tabs.pet")}</h1>
          <p className="text-sm text-text-secondary">{t("desktopPet.description")}</p>
        </div>
        {prefs && <Button variant="outline" size="sm" className="mt-0.5 bg-elevated-bg hover:bg-ui-tint"
          onClick={() => void change(current => ({ enabled: !isPetAwake(current) }))}>
          {t(awake ? "desktopPet.turnOff" : "desktopPet.turnOn")}
        </Button>}
      </div>
      {!nativePet && <p className="text-sm text-text-secondary">{t("desktopPet.desktopOnly")}</p>}
      {nativePet && !snapshot && !error && <p role="status" className="text-sm text-text-secondary">{t("desktopPet.loading")}</p>}
      {error && !customize && <div role="alert" className="mb-4 rounded-lg border border-border-theme p-3 text-sm">
        <p className="text-red-500">{error}</p>
        {(!snapshot || snapshot.assetsReady === false) && <Button size="sm" variant="ghost" className="mt-2" onClick={() => { setError(""); setLoad(n => n + 1); }}>{t("desktopPet.retry")}</Button>}
      </div>}
      {snapshot && prefs && pet && <>
        <div className="pet-stage relative rounded-xl border border-border-theme bg-elevated-bg px-5 pb-3" data-app-surface="card">
          {visible && (snapshot.assetsReady === false
            ? <div role="status" className="grid h-40 place-items-center text-sm text-text-secondary">{t("desktopPet.loading")}</div>
            : <PetPreview pet={pet} root={snapshot.resourceRoot} />)}
          <div className="pet-stage-action flex justify-end">
            <Popover morph={false} open={customize && visible} onOpenChange={open => {
              if (open) { setSize(String(prefs.size)); setError(""); }
              setCustomize(open);
            }}>
              <PopoverTrigger render={<Button variant="secondary" size="sm" className="whitespace-nowrap" />}>
                {t("desktopPet.customize")}
              </PopoverTrigger>
              <PopoverContent align="end" className="max-h-[var(--available-height)] w-[316px] max-w-[calc(100vw-2rem)] overflow-y-auto rounded-[20px] p-[17px] text-sm">
                <PopoverTitle className="mb-3.5 text-base font-semibold leading-6">{t("desktopPet.customize")}</PopoverTitle>
                <form className="flex items-center gap-2.5" onSubmit={event => void saveSize(event)}>
                  <label className="flex min-w-0 flex-1 items-center gap-2.5 whitespace-nowrap">
                    {t("desktopPet.size")}
                    <span className="relative min-w-0 flex-1">
                      <Input type="text" inputMode="numeric" value={size} aria-invalid={!validSize} aria-describedby={rangeId}
                        onChange={event => setSize(event.target.value)} className="h-10 min-w-0 rounded-xl bg-elevated-bg pl-3 pr-8" />
                      <span className="pointer-events-none absolute inset-y-0 right-2 flex items-center text-xs text-text-secondary" aria-hidden="true">px</span>
                    </span>
                  </label>
                  <Button type="submit" variant="secondary" size="sm" className="whitespace-nowrap"
                    disabled={!validSize}>{t("desktopPet.apply")}</Button>
                </form>
                <p id={rangeId} className={validSize ? "sr-only" : "mt-1 text-xs text-text-secondary"}>
                  {snapshot.sizeMin}–{snapshot.sizeMax} px
                </p>
                <div className="mt-3.5 space-y-3.5 border-t border-border-theme pt-3.5">
                  {(["alwaysOnTop", "followWork", "bubbles"] as const).map(key => (
                    <label key={key} className="flex cursor-pointer items-center justify-between gap-3 leading-5">
                      <span>{t(`desktopPet.${key}`)}</span>
                      <Switch checked={prefs[key]} onCheckedChange={checked => void change({ [key]: checked })} />
                    </label>
                  ))}
                </div>
                <div className="mt-3.5 flex flex-wrap items-center justify-between gap-2 border-t border-border-theme pt-3.5 text-text-secondary">
                  <Button variant="ghost" size="sm" className="-mx-2 -my-1.5 h-[30px] px-2 text-[13px] leading-[18px]"
                    onClick={() => void run(resetPet)}>
                    <RotateCcw size={16} aria-hidden="true" />{t("desktopPet.reset")}
                  </Button>
                  <span className="flex items-center gap-2 text-xs">
                    <MessageCircle size={16} aria-hidden="true" />{t("desktopPet.chat")}
                  </span>
                </div>
                {error && <p role="alert" className="mt-2 text-xs text-red-500">{error}</p>}
              </PopoverContent>
            </Popover>
          </div>
        </div>
        <div className="mb-3 mt-5 flex items-center justify-between gap-2">
          <h2 className="preference-heading">{t("desktopPet.collection")}</h2>
          {onCreatePet && <Button variant="outline" size="sm" onClick={onCreatePet}>
            <Plus size={16} aria-hidden="true" /> {t("desktopPet.create")}
          </Button>}
        </div>
        <div className="pet-gallery grid gap-3">
          {snapshot.catalog.characters.map(character => {
            const name = petDisplayName(character, t);
            const selected = character.id === pet.id;
            const installed = !missingPacks.has(character.id);
            const pending = download?.id === character.id;
            const actionLabel = pending ? `${download.percent}%` : installed
              ? t("desktopPet.actionCount", { count: Object.keys(character.actions).length })
              : t("desktopPet.download");
            return <div key={character.id} data-pet-card={character.id} className="min-w-0">
              <Button variant="outline" aria-label={name} aria-pressed={selected}
                aria-busy={pending} disabled={pending}
                onClick={() => void select(character.id, installed)}
                className={cn("group relative h-auto min-h-0 w-full overflow-hidden rounded-2xl bg-hover-bg p-0 shadow-none hover:bg-ui-tint",
                  selected && "border-primary ring-1 ring-inset ring-primary")}>
                {selected && <Check size={14} className="absolute right-3 top-3 z-10 text-primary" aria-hidden="true" />}
                {snapshot.assetsReady === false
                  ? <span className="block h-full w-full bg-hover-bg" aria-hidden="true" />
                  : <img src={petAsset(snapshot.resourceRoot, character.thumbnail)} alt="" className="block h-full w-full object-contain" />}
                {!installed && <span className="pointer-events-none absolute inset-0 grid place-items-center bg-black/20 text-white opacity-0 transition-opacity group-hover:opacity-100">
                  <Download aria-hidden="true" size={24} />
                </span>}
              </Button>
              <div className="mt-1.5 flex min-h-6 min-w-0 items-center justify-between gap-2 px-1">
                <span className="min-w-0 truncate text-sm font-medium">{name}</span>
                <span className={cn("shrink-0 text-xs font-normal text-text-secondary", !installed && "pet-download")}>
                  {!installed && !pending && <Download aria-hidden size={12} />}{actionLabel}
                </span>
              </div>
            </div>;
          })}
        </div>
      </>}
    </section>
  );
}
