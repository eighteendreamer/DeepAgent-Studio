import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../components/shadcn/button";
import { PetPlayer } from "./PetPlayer";
import type { Character } from "./api";
import zh from "../locales/zh.json";

// Translate only catalog defaults. Imported pets and renamed characters keep their names.
export function petDisplayName(character: Character, t: import("i18next").TFunction) {
  const names: Record<string, string> = zh.desktopPet.names;
  if (names[character.id] !== character.name) return character.name;
  return t(`desktopPet.names.${character.id}`, { defaultValue: character.name });
}

/** The mounted player owns the displayed frame. Selection is only a request;
 * captions follow the frame that actually reached the compositor.
 */
export function PetPreview({ pet, root }: { pet: Character; root: string }) {
  const { t } = useTranslation();
  const [presented, setPresented] = useState(pet);
  const name = petDisplayName(presented, t);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => setFailed(false), [pet.id]);
  return <div className="mx-auto flex min-h-48 max-w-sm flex-col items-center justify-center gap-1 text-center"
    data-pet-preview data-requested-pet={pet.id} data-presented-pet={presented.id}>
    <div className="relative h-40 w-full" role="img" aria-label={name}>
      <PetPlayer character={pet} root={root} state="idle" variant={attempt} active smooth
        onReady={() => undefined} onEnded={() => undefined} onFailure={() => setFailed(true)}
        onPresented={character => { setPresented(character); setFailed(false); }} />
    </div>
    <div className="text-sm font-semibold">{name}</div>
    <p className="text-xs text-text-secondary">{t("desktopPet.actionCount", { count: Object.keys(presented.actions).length })}</p>
    <div className="flex h-8 items-center gap-2 text-xs text-text-secondary">
      {failed && <><span role="status">{t("desktopPet.previewFailed")}</span>
        <Button variant="ghost" size="sm" onClick={() => { setFailed(false); setAttempt(value => value + 1); }}>{t("desktopPet.retry")}</Button></>}
    </div>
  </div>;
}
