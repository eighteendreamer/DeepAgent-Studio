import { useContext, useEffect, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { Check, MessageCircle, Plus, RotateCcw } from "lucide-react";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Input } from "../shadcn/input";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "../shadcn/popover";
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "../shadcn/tooltip";
import { cn } from "../shadcn/utils";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";
import { getPet, isPetAwake, listenPet, nativePet, petAsset, resetPet, resolveAction, updatePet,
  type Character, type PetSnapshot, type Preferences } from "../../pet/api";

function PetPreview({ pet, root }: { pet: Character; root: string }) {
  const [failed, setFailed] = useState(false);
  const idle = resolveAction(pet, "idle");
  const thumbnail = petAsset(root, pet.thumbnail);
  return idle && !failed
    ? <video src={petAsset(root, idle.file)} poster={thumbnail} aria-label={pet.name}
        autoPlay muted loop playsInline onError={() => setFailed(true)} className="h-40 w-full object-contain" />
    : <img src={thumbnail} alt={pet.name} className="h-40 w-full object-contain" />;
}

export function PetSettings({ onCreatePet }: { onCreatePet?: () => void }) {
  const { t } = useTranslation();
  const visible = useContext(SurfaceVisibility);
  const [snapshot, setSnapshot] = useState<PetSnapshot>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [customize, setCustomize] = useState(false);
  const [size, setSize] = useState("");
  const [load, setLoad] = useState(0);

  useEffect(() => {
    if (!nativePet || !visible) return;
    let active = true;
    let latest: Preferences | undefined;
    const listener = listenPet<Preferences>("preferences", preferences => {
      latest = preferences;
      if (active) setSnapshot(current => current && { ...current, preferences });
    });
    const catalogListener = listenPet("catalog", () => { if (active) setLoad(n => n + 1); });
    void listener.then(getPet).then(value => {
      if (active) setSnapshot(latest ? { ...value, preferences: latest } : value);
    }).catch(reason => { if (active) setError(String(reason)); });
    return () => { active = false; void listener.then(unlisten => unlisten(), () => undefined); void catalogListener.then(unlisten => unlisten(), () => undefined); };
  }, [load, visible]);

  useEffect(() => { if (!visible) setCustomize(false); }, [visible]);

  const run = async (task: () => Promise<unknown>) => {
    setBusy(true);
    setError("");
    try { await task(); return true; }
    catch (reason) { setError(String(reason)); return false; }
    finally { setBusy(false); }
  };
  const change = (patch: Partial<Preferences>) => run(async () => {
    const preferences = await updatePet(patch);
    setSnapshot(current => current && { ...current, preferences });
  });
  const prefs = snapshot?.preferences;
  const pet = snapshot?.catalog.characters.find(item => item.id === prefs?.characterId);
  const awake = isPetAwake(prefs);
  const pixels = Number(size);
  const validSize = snapshot && /^[0-9]+$/.test(size) && pixels >= snapshot.sizeMin && pixels <= snapshot.sizeMax;
  const saveSize = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!validSize || busy) return;
    if (await change({ size: pixels })) setCustomize(false);
  };

  return (
    <section className="max-w-[700px] text-text-base">
      <div className="mb-6 flex items-start justify-between gap-4">
        <div>
          <h1 className="mb-2 text-2xl font-semibold">{t("settings.tabs.pet")}</h1>
          <p className="text-[13px] text-text-secondary">{t("desktopPet.description")}</p>
        </div>
        {prefs && <Button variant="outline" size="sm" className="mt-0.5 bg-elevated-bg hover:bg-ui-tint"
          disabled={busy} onClick={() => void change({ enabled: !awake })}>
          {t(awake ? "desktopPet.turnOff" : "desktopPet.turnOn")}
        </Button>}
      </div>
      {!nativePet && <p className="text-sm text-text-secondary">{t("desktopPet.desktopOnly")}</p>}
      {nativePet && !snapshot && !error && <p role="status" className="text-sm text-text-secondary">{t("desktopPet.loading")}</p>}
      {error && !customize && <div role="alert" className="mb-4 rounded-lg border border-border-theme p-3 text-sm">
        <p className="text-red-500">{error}</p>
        {!snapshot && <Button size="sm" variant="ghost" className="mt-2" onClick={() => { setError(""); setLoad(n => n + 1); }}>{t("desktopPet.retry")}</Button>}
      </div>}
      {snapshot && prefs && pet && <>
        <div className="rounded-xl border border-border-theme bg-elevated-bg px-4 pb-3 pt-4">
          <div className="mx-auto flex min-h-48 max-w-sm flex-col items-center justify-center gap-1 text-center">
            {visible && <PetPreview key={pet.id} pet={pet} root={snapshot.resourceRoot} />}
            <div className="text-sm font-semibold">{pet.name}</div>
            <p className="text-xs text-text-secondary">{t("desktopPet.actionCount", { count: Object.keys(pet.actions).length })}</p>
          </div>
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
                        title={`${snapshot.sizeMin}–${snapshot.sizeMax} px`} disabled={busy}
                        onChange={event => setSize(event.target.value)} className="h-8 min-w-0 bg-elevated-bg pl-2 pr-7" />
                      <span className="pointer-events-none absolute inset-y-0 right-2 flex items-center text-xs text-text-secondary" aria-hidden="true">px</span>
                    </span>
                  </label>
                  <Button type="submit" variant="outline" size="sm" className="whitespace-nowrap bg-elevated-bg hover:bg-ui-tint"
                    disabled={!validSize || busy}>{t("desktopPet.apply")}</Button>
                </form>
                <div className="mt-3 space-y-2 border-t border-border-theme pt-3">
                  {(["alwaysOnTop", "followWork", "bubbles"] as const).map(key => (
                    <label key={key} className="flex items-center justify-between gap-3 text-[13px]">
                      <span>{t(`desktopPet.${key}`)}</span>
                      <Checkbox checked={prefs[key]} disabled={busy} onCheckedChange={checked => void change({ [key]: checked === true })} />
                    </label>
                  ))}
                </div>
                <div className="mt-3 flex items-center gap-1 border-t border-border-theme pt-2">
                  <TooltipProvider delay={250}>
                    <Tooltip>
                      <TooltipTrigger render={<Button variant="ghost" size="icon" className="size-8"
                        aria-label={t("desktopPet.reset")} disabled={busy} onClick={() => void run(resetPet)} />}>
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
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
          {snapshot.catalog.characters.map(character => {
            const selected = character.id === pet.id;
            return <Button key={character.id} variant="outline" aria-pressed={selected} disabled={busy}
              onClick={() => { if (!selected) void change({ characterId: character.id }); }}
              className={cn("relative h-auto min-h-36 flex-col gap-2 rounded-xl bg-elevated-bg p-3 shadow-none hover:bg-ui-tint disabled:opacity-100",
                selected && "ring-1 ring-border-theme")}>
              {selected && <Check size={14} className="absolute right-3 top-3 text-text-secondary" aria-hidden="true" />}
              <img src={petAsset(snapshot.resourceRoot, character.thumbnail)} alt="" className="h-20 w-full object-contain" />
              <span className="text-center">{character.name}</span>
              <span className="text-xs font-normal text-text-secondary">{t("desktopPet.actionCount", { count: Object.keys(character.actions).length })}</span>
            </Button>;
          })}
        </div>
      </>}
    </section>
  );
}
