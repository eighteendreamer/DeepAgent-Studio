import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../components/shadcn/button";
import type { ToolCall } from "../types";
import { getPet, petAsset } from "./api";

interface Preview { id: string; name: string; nap: boolean }
type Motion = "idle" | "run" | "right" | "nap";

export function readPetPreview(tool: ToolCall): Preview | undefined {
  if (tool.name !== "pet_create" || tool.status !== "ok") return;
  let value: unknown = tool.output;
  if (typeof value === "string") {
    try { value = JSON.parse(value); } catch { return; }
  }
  if (!value || typeof value !== "object") return;
  const { pet_preview_id: id, name, nap } = value as Record<string, unknown>;
  if (typeof id !== "string" || !/^pet-[a-zA-Z0-9]{6,40}$/.test(id) || typeof name !== "string") return;
  return { id, name, nap: nap === true };
}

export function PetPreviewCard({ preview }: { preview: Preview }) {
  const { t } = useTranslation();
  const [root, setRoot] = useState("");
  const [installed, setInstalled] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [error, setError] = useState("");
  const [decoded, setDecoded] = useState<Partial<Record<Motion, boolean>>>({});
  const label = (key: string) => t(`desktopPet.creation.${key}`);
  const actions: Motion[] = preview.nap ? ["idle", "run", "right", "nap"] : ["idle", "run", "right"];
  useEffect(() => {
    let active = true;
    void getPet().then(snapshot => {
      if (!active) return;
      const exists = snapshot.catalog.characters.some(character => character.id === preview.id);
      setInstalled(exists);
      setRoot(snapshot.resourceRoot);
    }).catch(reason => { if (active) setError(String(reason)); });
    return () => { active = false; };
  }, [preview.id]);
  const install = async () => {
    setInstalling(true);
    setError("");
    try {
      await invoke("pet_install_custom", { id: preview.id });
      setInstalled(true);
    } catch (reason) { setError(String(reason)); }
    finally { setInstalling(false); }
  };
  const folder = `${installed ? "custom" : "staging"}/${preview.id}`;
  return <section aria-label={label("preview")} className="min-w-0 space-y-3 rounded-xl border border-border-theme p-4">
    <div className="font-medium">{preview.name}</div>
    {root && <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
      {actions.map(action => <figure key={action} className="min-w-0 rounded-lg border border-border-theme text-center">
        <video src={petAsset(root, `${folder}/${action === "right" ? "run" : action}.webm`)}
          poster={petAsset(root, `${folder}/poster.png`)} autoPlay muted loop playsInline preload="auto"
          onLoadedData={() => setDecoded(current => ({ ...current, [action]: true }))}
          onError={() => { if (!installing) setError(label("previewFailed")); }}
          className={`h-24 w-full object-contain ${action === "right" ? "-scale-x-100" : ""}`} />
        <figcaption className="p-2 text-sm">{label(action)}</figcaption>
      </figure>)}
    </div>}
    {error && <p role="alert" className="break-words text-sm text-red-600 dark:text-red-400">{error}</p>}
    {installed ? <p role="status" className="text-sm text-text-secondary">{label("installed")}</p> :
      <Button size="sm" disabled={installing || !actions.every(action => decoded[action])} onClick={() => void install()}>{label("install")}</Button>}
  </section>;
}
