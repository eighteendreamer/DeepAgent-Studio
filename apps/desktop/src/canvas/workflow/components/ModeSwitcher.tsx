import { useTranslation } from "react-i18next";
import { useCanvasStore } from "../store/canvasStore";
import type { CanvasMode } from "../types";

const MODES: CanvasMode[] = ["creative", "professional"];

export function ModeSwitcher() {
  const { t } = useTranslation();
  const mode = useCanvasStore((s) => s.mode);
  const setMode = useCanvasStore((s) => s.setMode);
  const settingsOpen = useCanvasStore((s) => s.settingsOpen);

  if (settingsOpen) return null;

  return (
    <div className="wf-mode" role="group" aria-label={t("canvas.mode.label")}>
      {MODES.map((m) => (
        <button
          key={m}
          onClick={() => setMode(m)}
          type="button"
          aria-pressed={mode === m}
        >
          {t(`canvas.mode.${m}`)}
        </button>
      ))}
    </div>
  );
}
