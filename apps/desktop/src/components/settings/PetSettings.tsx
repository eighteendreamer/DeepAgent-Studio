import { useContext, useEffect, useRef, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Check, Download, MessageCircle, Plus, RotateCcw } from "lucide-react";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Input } from "../shadcn/input";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "../shadcn/popover";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "../shadcn/tooltip";
import { cn } from "../shadcn/utils";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";
import { downloadPetCharacter, getPet, getPetPreferences, isPetAwake, listenPet, nativePet, petAsset, preparePetAssets, resetPet, updatePet,
  type PetSnapshot, type Preferences } from "../../pet/api";
import { PetPreview } from "../../pet/PetPreview";
import { createPetPreferenceQueue, type PetPreferenceEdit } from "../../pet/preferences";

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
    if (!installed) {
      setDownload({ id, percent: 0 });
      const listener = listenPet<[string, number]>("download", ([key, percent]) => {
        if (key === id) setDownload({ id, percent });
      });
      try {
        if (!await run(async () => {
          await listener;
          await downloadPetCharacter(id);
        })) return;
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
  const pixels = Number(size);
  const validSize = snapshot && /^[0-9]+$/.test(size) && pixels >= snapshot.sizeMin && pixels <= snapshot.sizeMax;
  const saveSize = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!validSize) return;
    if (await change({ size: pixels })) setCustomize(false);
  };

  return (
    <section className="max-w-[700px] text-text-base">
      <div className="mb-6 flex items-start justify-between gap-4">
        <div>
          <h1 className="mb-2 text-2xl font-semibold">{t("settings.tabs.pet")}</h1>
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
        <div className="rounded-xl border border-border-theme bg-elevated-bg px-4 pb-3 pt-4">
          {visible && (snapshot.assetsReady === false
            ? <div role="status" className="grid h-40 place-items-center text-sm text-text-secondary">{t("desktopPet.loading")}</div>
            : <PetPreview pet={pet} root={snapshot.resourceRoot} />)}
          <div className="flex justify-end">
            <Popover morph={false} open={customize && visible} onOpenChange={open => {
              if (open) { setSize(String(prefs.size)); setError(""); }
              setCustomize(open);
            }}>
              <PopoverTrigger render={<Button variant="outline" size="sm" className="whitespace-nowrap bg-elevated-bg hover:bg-ui-tint" />}>
                {t("desktopPet.customize")}
              </PopoverTrigger>
              <PopoverContent align="end" className="max-h-[var(--available-height)] w-56 max-w-[calc(100vw-2rem)] overflow-y-auto p-3">
                <PopoverTitle className="mb-3 text-sm font-semibold">{t("desktopPet.customize")}</PopoverTitle>
                <form className="flex items-center gap-2" onSubmit={event => void saveSize(event)}>
                  <label className="flex min-w-0 flex-1 items-center gap-2 whitespace-nowrap text-[13px]">
                    {t("desktopPet.size")}
                    <span className="relative min-w-0 flex-1">
                      <Input type="text" inputMode="numeric" value={size} aria-invalid={!validSize}
                        title={`${snapshot.sizeMin}–${snapshot.sizeMax} px`}
                        onChange={event => setSize(event.target.value)} className="h-8 min-w-0 bg-elevated-bg pl-2 pr-7" />
                      <span className="pointer-events-none absolute inset-y-0 right-2 flex items-center text-xs text-text-secondary" aria-hidden="true">px</span>
                    </span>
                  </label>
                  <Button type="submit" variant="outline" size="sm" className="whitespace-nowrap bg-elevated-bg hover:bg-ui-tint"
                    disabled={!validSize}>{t("desktopPet.apply")}</Button>
                </form>
                <div className="mt-3 space-y-2 border-t border-border-theme pt-3">
                  {(["alwaysOnTop", "followWork", "bubbles"] as const).map(key => (
                    <label key={key} className="flex items-center justify-between gap-3 text-[13px]">
                      <span>{t(`desktopPet.${key}`)}</span>
                      <Checkbox checked={prefs[key]} onCheckedChange={checked => void change({ [key]: checked === true })} />
                    </label>
                  ))}
                </div>
                <div className="mt-3 flex items-center gap-1 border-t border-border-theme pt-2">
                  <TooltipProvider delay={250}>
                    <Tooltip>
                      <TooltipTrigger render={<Button variant="ghost" size="icon" className="size-8"
                        aria-label={t("desktopPet.reset")} onClick={() => void run(resetPet)} />}>
                        <RotateCcw size={15} aria-hidden="true" />
                      </TooltipTrigger>
                      <TooltipContent>{t("desktopPet.reset")}</TooltipContent>
                    </Tooltip>
                    <Tooltip>
                      <TooltipTrigger render={<Button variant="ghost" size="icon" className="size-8 opacity-45 hover:bg-transparent hover:text-text-secondary"
                        aria-label={t("desktopPet.chat")} aria-disabled="true" />}>
                        <MessageCircle size={15} aria-hidden="true" />
                      </TooltipTrigger>
                      <TooltipContent>{t("desktopPet.chat")}</TooltipContent>
                    </Tooltip>
                  </TooltipProvider>
                </div>
                {error && <p role="alert" className="mt-2 text-xs text-red-500">{error}</p>}
              </PopoverContent>
            </Popover>
          </div>
        </div>
        <div className="mb-3 mt-6 flex items-center justify-between gap-2">
          <h2 className="text-sm font-semibold">{t("desktopPet.collection")}</h2>
          {onCreatePet && <Button variant="outline" size="sm" onClick={onCreatePet}>
            <Plus size={16} aria-hidden="true" /> {t("desktopPet.create")}
          </Button>}
        </div>
        <div className="grid grid-cols-2 gap-x-3 gap-y-5 sm:grid-cols-3">
          {snapshot.catalog.characters.map(character => {
            const selected = character.id === pet.id;
            const installed = !missingPacks.has(character.id);
            const pending = download?.id === character.id;
            const actionLabel = pending ? `${download.percent}%` : installed
              ? t("desktopPet.actionCount", { count: Object.keys(character.actions).length })
              : t("desktopPet.download");
            return <div key={character.id} data-pet-card={character.id} className="min-w-0">
              <Button variant="outline" aria-label={character.name} aria-pressed={selected}
                aria-busy={pending} disabled={pending}
                onClick={() => void select(character.id, installed)}
                className={cn("group relative h-auto min-h-0 aspect-video w-full overflow-hidden rounded-xl bg-elevated-bg p-0 shadow-none hover:bg-ui-tint",
                  selected && "ring-1 ring-border-theme")}>
                {selected && <Check size={14} className="absolute right-3 top-3 z-10 text-text-secondary" aria-hidden="true" />}
                {snapshot.assetsReady === false
                  ? <span className="block h-full w-full bg-hover-bg" aria-hidden="true" />
                  : <img src={petAsset(snapshot.resourceRoot, character.thumbnail)} alt="" className="block h-full w-full object-contain" />}
                {!installed && <span className="pointer-events-none absolute inset-0 grid place-items-center bg-black/20 text-white opacity-0 transition-opacity group-hover:opacity-100">
                  <Download aria-hidden="true" size={24} />
                </span>}
              </Button>
              <div className="mt-2 flex min-w-0 items-center justify-between gap-2 px-1">
                <span className="min-w-0 truncate text-sm font-medium">{character.name}</span>
                <span className="shrink-0 text-xs font-normal text-text-secondary">{actionLabel}</span>
              </div>
            </div>;
          })}
        </div>
      </>}
    </section>
  );
}
