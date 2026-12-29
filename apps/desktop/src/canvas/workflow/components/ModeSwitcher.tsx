import { useCanvasStore } from "../store/canvasStore";
import type { CanvasMode } from "../types";

const MODES: Array<{ key: CanvasMode; label: string }> = [
  { key: "creative", label: "创作" },
  { key: "professional", label: "专业" },
];

export function ModeSwitcher() {
  const mode = useCanvasStore((s) => s.mode);
  const setMode = useCanvasStore((s) => s.setMode);
  const settingsOpen = useCanvasStore((s) => s.settingsOpen);

  if (settingsOpen) return null;

  return (
    <div className="wf-mode" role="group" aria-label="画布模式">
      {MODES.map((m) => (
        <button
          key={m.key}
          onClick={() => setMode(m.key)}
          type="button"
          aria-pressed={mode === m.key}
        >
          {m.label}
        </button>
      ))}
    </div>
  );
}
