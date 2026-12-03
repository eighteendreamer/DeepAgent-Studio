import { useEffect, useState } from "react";
import { Switch } from "../shadcn/arc/switch";
import {
  readProjectMapDebugButtonVisible,
  writeProjectMapDebugButtonVisible,
  writeProjectMapDebugEnabled,
} from "../project-map/ProjectMapDebugView";

export function ProjectMapDebugSettings() {
  const [buttonVisible, setButtonVisible] = useState(() => readProjectMapDebugButtonVisible());

  const updateButtonVisible = (next: boolean) => {
    setButtonVisible(next);
    writeProjectMapDebugButtonVisible(next);
    if (!next) {
      writeProjectMapDebugEnabled(false);
    }
  };

  useEffect(() => {
    const onDebugButtonVisibleChanged = (event: Event) => {
      setButtonVisible(Boolean((event as CustomEvent<boolean>).detail));
    };
    window.addEventListener("deepagent:project-map-debug-button-visible-changed", onDebugButtonVisibleChanged);
    return () => window.removeEventListener("deepagent:project-map-debug-button-visible-changed", onDebugButtonVisibleChanged);
  }, []);

  return (
    <section className="w-full space-y-8">
      <header className="space-y-1">
        <h1 className="text-2xl font-semibold text-text-base">项目地图调试</h1>
      </header>

      <div className="rounded-xl border border-border-theme bg-white shadow-[0_1px_2px_rgb(0,0,0,0.02)]">
        <div className="flex items-center justify-between gap-6 p-4">
          <div className="min-w-0">
            <h2 className="text-[14px] font-medium text-text-base">显示面板 Debug 按钮</h2>
          </div>
          <Switch checked={buttonVisible} onCheckedChange={updateButtonVisible} aria-label="显示面板 Debug 按钮" />
        </div>
      </div>
    </section>
  );
}
