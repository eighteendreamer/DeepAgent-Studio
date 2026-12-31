import { useTranslation } from "react-i18next";
import { HoverInfo } from "../../../../components/ui/HoverInfo";
import { FolderOpen, Download, Upload } from "lucide-react";
import { Button } from "../../../../components/shadcn/button";
import { Input } from "../../../../components/shadcn/input";
import { Label } from "../../../../components/shadcn/label";
import { useCanvasSettingsStore } from "../../store/canvasSettingsStore";
import { useCanvasStore } from "../../store/canvasStore";
import { useCreativeStore } from "../../store/creativeStore";
import { useProfessionalStore } from "../../store/professionalStore";
import { isTauri } from "../../../../api";
import {
  exportWorkflow,
  downloadWorkflow,
  parseWorkflowImport,
} from "../../utils/workflowImportExport";
import { useRef } from "react";
import { TEXT_PRIMARY, TEXT_SECONDARY, TEXT_MUTED, BORDER_COLOR, CARD_BG, INPUT_BG } from "../CanvasSettingsDialog";

async function pickDirectory(title: string): Promise<string | null> {
  if (!isTauri()) return null;
  const mod = await import("@tauri-apps/plugin-dialog");
  const selected = await mod.open({ directory: true, multiple: false, title });
  if (typeof selected === "string") return selected;
  return null;
}

interface DirRowProps {
  label: string;
  desc: string;
  value: string;
  onBrowse: () => void;
  onClear: () => void;
  disabled: boolean;
  disabledHint: string;
}

function DirRow({ label, desc, value, onBrowse, onClear, disabled, disabledHint }: DirRowProps) {
  const { t } = useTranslation();
  return (
    <div
      className="rounded-2xl border px-3 py-3 space-y-2"
      style={{ borderColor: BORDER_COLOR, background: CARD_BG }}
    >
      <div>
        <Label className="text-sm font-medium" style={{ color: TEXT_PRIMARY }}>
          {label}
        </Label>
        <div className="text-xs" style={{ color: TEXT_MUTED }}>
          {desc}
        </div>
      </div>
      <div className="flex items-center gap-2">
        <Input
          readOnly
          value={value}
          placeholder={disabled ? disabledHint : t("gitIdentity.notSet")}
          className="h-8 flex-1 text-[12px]"
          style={{ background: INPUT_BG, borderColor: BORDER_COLOR, color: TEXT_PRIMARY }}
        />
        <HoverInfo content={disabled ? disabledHint : t("settings.browser.browse")}><Button
          variant="outline"
          size="sm"
          className="h-8 text-[12px]"
          disabled={disabled}

          onClick={onBrowse}
          style={{ borderColor: BORDER_COLOR, color: TEXT_SECONDARY, background: "transparent" }}
        >
          <FolderOpen size={16} className="mr-1" />
          {t("settings.browser.browse")}
        </Button></HoverInfo>
        {value && (
          <Button
            variant="ghost"
            size="sm"
            className="h-8 text-[12px]"
            onClick={onClear}
            style={{ color: TEXT_SECONDARY }}
          >
            {t("advancedConfig.clear")}
          </Button>
        )}
      </div>
    </div>
  );
}

export function WorkspaceSettingsTab() {
  const { t } = useTranslation();
  const workspace = useCanvasSettingsStore((s) => s.workspace);
  const setWorkspaceDir = useCanvasSettingsStore((s) => s.setWorkspaceDir);
  const mode = useCanvasStore((s) => s.mode);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const tauri = isTauri();

  const handleBrowse = async (kind: "imageDir" | "videoDir") => {
    const dir = await pickDirectory(t("canvas.workspaceSettings.chooseCache"));
    if (dir) setWorkspaceDir(kind, dir);
  };

  const handleExport = () => {
    const store = mode === "creative" ? useCreativeStore.getState() : useProfessionalStore.getState();
    const data = exportWorkflow(mode, store.nodes, store.edges);
    downloadWorkflow(data, `workflow-${mode}-${Date.now()}.json`);
  };

  const handleImportClick = () => {
    fileInputRef.current?.click();
  };

  const handleImportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;

    const text = await file.text();
    const result = parseWorkflowImport(text);

    if (!result.ok || !result.data) {
      window.alert(t("canvas.workspaceSettings.importFailed", { error: result.error }));
      return;
    }

    if (result.data.mode !== mode) {
      const confirmed = window.confirm(
        t("canvas.workspaceSettings.switchMode", { source: t(result.data.mode === "creative" ? "canvas.mode.creative" : "canvas.mode.professional"), current: t(mode === "creative" ? "canvas.mode.creative" : "canvas.mode.professional") }),
      );
      if (!confirmed) return;
      useCanvasStore.getState().setMode(result.data.mode);
    }

    const store = result.data.mode === "creative" ? useCreativeStore.getState() : useProfessionalStore.getState();
    store.pushHistory();
    store.setNodes(result.data.nodes);
    store.setEdges(result.data.edges);

    window.alert(t("canvas.workspaceSettings.imported"));
    e.target.value = "";
  };

  return (
    <>
      <h2 className="text-xl font-semibold mb-1.5" style={{ color: TEXT_PRIMARY }}>
        {t("chatView.bottomPanel.workspace")}
      </h2>
      <p className="text-xs mb-[18px]" style={{ color: TEXT_MUTED }}>
        {t("canvas.workspaceSettings.hint")}
      </p>

      {/* Import/Export */}
      <div className="mb-6 p-4 rounded-2xl border" style={{ borderColor: BORDER_COLOR, background: CARD_BG }}>
        <Label className="text-sm font-medium mb-3 block" style={{ color: TEXT_PRIMARY }}>
          {t("canvas.workspaceSettings.transfer")}
        </Label>
        <div className="flex items-center gap-2">
          <Button
            variant="outline"
            size="sm"
            className="h-8 text-[12px]"
            onClick={handleExport}
            style={{ borderColor: BORDER_COLOR, color: TEXT_SECONDARY, background: "transparent" }}
          >
            <Download size={16} className="mr-1" />
            {t("plugins.recording.export")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            className="h-8 text-[12px]"
            onClick={handleImportClick}
            style={{ borderColor: BORDER_COLOR, color: TEXT_SECONDARY, background: "transparent" }}
          >
            <Upload size={16} className="mr-1" />
            {t("settings.general.generalSection.importBtn")}
          </Button>
          <input
            ref={fileInputRef}
            type="file"
            accept=".json"
            className="hidden"
            onChange={handleImportFile}
          />
        </div>
        <div className="text-xs mt-2" style={{ color: TEXT_MUTED }}>
          {t("canvas.workspaceSettings.transferHint")}
        </div>
      </div>

      <div className="space-y-4">
        <DirRow
          label={t("canvas.workspaceSettings.imageDir")}
          desc={t("canvas.workspaceSettings.imageHint")}
          value={workspace.imageDir}
          onBrowse={() => handleBrowse("imageDir")}
          onClear={() => setWorkspaceDir("imageDir", "")}
          disabled={!tauri}
          disabledHint={t("canvas.workspaceSettings.desktopOnly")}
        />
        <DirRow
          label={t("canvas.workspaceSettings.videoDir")}
          desc={t("canvas.workspaceSettings.videoHint")}
          value={workspace.videoDir}
          onBrowse={() => handleBrowse("videoDir")}
          onClear={() => setWorkspaceDir("videoDir", "")}
          disabled={!tauri}
          disabledHint={t("canvas.workspaceSettings.desktopOnly")}
        />
      </div>
    </>
  );
}
