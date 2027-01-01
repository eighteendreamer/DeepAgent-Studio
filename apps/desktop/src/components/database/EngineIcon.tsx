import { catalog, type Engine } from "./catalog";

const logos = import.meta.glob<string>("./icons/*.{svg,webp,png}", { eager: true, query: "?url", import: "default" });

export function EngineIcon({ engine, size = 24 }: { engine: Engine; size?: number }) {
  return <img alt="" draggable={false} className="shrink-0 object-contain" width={size} height={size}
    style={{ width: size, height: size }} src={logos["./icons/" + catalog[engine].icon]} />;
}
