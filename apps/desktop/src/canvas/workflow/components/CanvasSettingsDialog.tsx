import { useTranslation } from "react-i18next";
import { useState } from "react";
import {
  Cpu,
  FolderOpen,
  Keyboard,
  Palette,
  type LucideIcon,
} from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogTitle,
} from "../../../components/shadcn/dialog";
import { useCanvasStore } from "../store/canvasStore";
import { ThemeSettingsTab } from "./settings/ThemeSettingsTab";
import { ModelSettingsTab } from "./settings/ModelSettingsTab";
import { WorkspaceSettingsTab } from "./settings/WorkspaceSettingsTab";
import { ShortcutsSettingsTab } from "./settings/ShortcutsSettingsTab";

type TabId = "theme" | "model" | "workspace" | "shortcuts";

interface TabDef {
  id: TabId;
  labelKey: string;
  Icon: LucideIcon;
}

const TABS: TabDef[] = [
  { id: "theme", labelKey: "settings.appearance.theme", Icon: Palette },
  { id: "model", labelKey: "settings.tabs.models", Icon: Cpu },
  { id: "workspace", labelKey: "chatView.bottomPanel.workspace", Icon: FolderOpen },
  { id: "shortcuts", labelKey: "canvas.shortcuts", Icon: Keyboard },
];

const NAV_BG = "var(--wf-nav)";
const NAV_BORDER = "var(--wf-border)";
const NAV_ITEM_ACTIVE = "var(--wf-control)";
const NAV_ITEM_HOVER = "var(--wf-card)";
const TEXT_PRIMARY = "var(--wf-ink)";
const TEXT_SECONDARY = "var(--wf-muted)";
const TEXT_MUTED = "var(--wf-muted)";
const BORDER_COLOR = "var(--wf-border)";
const CARD_BG = "var(--wf-card)";
const INPUT_BG = "var(--wf-panel)";
const ACCENT = "var(--wf-accent)";

function TabContent({ tab }: { tab: TabId }) {
  switch (tab) {
    case "theme":
      return <ThemeSettingsTab />;
    case "model":
      return <ModelSettingsTab />;
    case "workspace":
      return <WorkspaceSettingsTab />;
    case "shortcuts":
      return <ShortcutsSettingsTab />;
  }
}

export function CanvasSettingsDialog() {
  const { t } = useTranslation();
  const settingsOpen = useCanvasStore((s) => s.settingsOpen);
  const closeSettings = useCanvasStore((s) => s.closeSettings);
  const [activeTab, setActiveTab] = useState<TabId>("theme");

  return (
    <Dialog open={settingsOpen} onOpenChange={(open) => { if (!open) closeSettings(); }}>
      <DialogContent
        className="wf-settings !rounded-[22px] p-0"
        backdropClassName="bg-black/60"
        zIndexClass="z-[10000]"
        style={{
          width: 1180,
          height: 760,
          maxWidth: "94vw",
          maxHeight: "90vh",
          background: "var(--wf-panel)",
          color: TEXT_PRIMARY,
          border: `1px solid ${NAV_BORDER}`,
        }}
      >
        <DialogTitle className="sr-only">{t("canvas.settings")}</DialogTitle>
        <div className="flex h-full min-h-0">
          <nav className="flex shrink-0 flex-col gap-[3px]"
            style={{
              width: 180,
              borderRight: `1px solid ${NAV_BORDER}`,
              background: NAV_BG,
              padding: "12px 8px",
              flexShrink: 0,
            }}
          >
            {TABS.map(({ id, labelKey, Icon }) => {
              const active = activeTab === id;
              return (
                <button
                  key={id}
                  onClick={() => setActiveTab(id)}
                  aria-pressed={active}
                  className="flex h-[38px] w-full items-center gap-2.5 rounded-xl px-3 text-left text-sm font-medium transition-colors"
                  style={{
                    background: active ? NAV_ITEM_ACTIVE : "transparent",
                    color: active ? TEXT_PRIMARY : TEXT_SECONDARY,
                  }}
                  onMouseEnter={(e) => {
                    if (!active) e.currentTarget.style.background = NAV_ITEM_HOVER;
                  }}
                  onMouseLeave={(e) => {
                    if (!active) e.currentTarget.style.background = "transparent";
                  }}
                >
                  <Icon size={16} strokeWidth={1.8} />
                  <span>{t(labelKey)}</span>
                </button>
              );
            })}
          </nav>
          <div
            className={`min-h-0 min-w-0 flex-1 overflow-x-hidden ${
              activeTab === "model" ? "overflow-hidden p-0" : "overflow-y-auto px-8 py-[26px]"
            }`}
          >
            <TabContent tab={activeTab} />
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}

export { TEXT_PRIMARY, TEXT_SECONDARY, TEXT_MUTED, BORDER_COLOR, CARD_BG, INPUT_BG, ACCENT };
