import { useTranslation } from "react-i18next";
import { useState } from "react";
import { Bug, FolderOpen } from "lucide-react";
import { openMobileDebugWindow } from "../../api";
import { INITIAL_SNAPSHOT } from "./mobileDebugTypes";
import { MobileProjectFiles } from "./MobileProjectFiles";

function PhonePreview() {
  const { t } = useTranslation();
  return (
    <div className="relative h-[min(76vh,720px)] w-[min(38vh,360px)] min-w-[250px] max-w-[calc(100%-20px)] rounded-[42px] border-[6px] border-[#34363e] bg-[#f4f5ff] p-[14px] pt-[34px] shadow-[0_18px_40px_rgba(0,0,0,0.42)]">
      <div className="absolute left-1/2 top-3 h-3 w-24 -translate-x-1/2 rounded-full bg-[#2d2f35]" />
      <div className="h-full overflow-hidden rounded-[29px] bg-[linear-gradient(155deg,#9f91ff_0%,#cfc9ff_37%,#f5f5ff_37%,#f5f5ff_100%)] p-4 text-[#3c3e55]">
        <div className="flex justify-between text-xs font-bold"><span>4:11</span><span>5G　▰</span></div>
        <div className="mt-7 text-[clamp(22px,3.4vh,30px)] font-extrabold leading-none">Sample App</div>
        <div className="mt-2 text-xs text-[#686b85]">{t("mobileDebug.home")}</div>
        <div className="mt-5 h-[clamp(120px,16vh,170px)] rounded-2xl bg-white/80 shadow-[0_5px_13px_rgba(79,70,145,0.12)]" />
        <div className="mt-3 grid grid-cols-2 gap-3"><div className="h-[clamp(74px,10vh,105px)] rounded-xl bg-white" /><div className="h-[clamp(74px,10vh,105px)] rounded-xl bg-white" /></div>
        <div className="mt-4 h-12 rounded-xl bg-[#6154c6]" />
      </div>
    </div>
  );
}

export function MobilePreviewPlugin({ projectPath }: { projectPath?: string | null }) {
  const { t } = useTranslation();
  const [view, setView] = useState<"preview" | "files">("preview");

  return (
    <div data-app-surface="mobile-preview" className="flex h-full min-h-0 min-w-0 flex-col overflow-hidden bg-bg-base">
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border-theme px-2">
        <button type="button" onClick={() => { void openMobileDebugWindow({ ...INITIAL_SNAPSHOT, projectPath }).catch(error => console.error(t("mobileDebug.openFailed"), error)); }} className="rounded-md px-3 py-1.5 text-sm text-text-secondary hover:bg-ui-tint"><Bug className="mr-1 inline size-3.5" />{t("mobileDebug.debug")}</button>
        <button type="button" onClick={() => setView("preview")} className={`rounded-md px-3 py-1.5 text-sm ${view === "preview" ? "bg-primary/20 text-primary" : "text-text-secondary hover:bg-ui-tint"}`}>{t("mobileDebug.preview")}</button>
        <button type="button" onClick={() => setView("files")} className={`rounded-md px-3 py-1.5 text-sm ${view === "files" ? "bg-primary/20 text-primary" : "text-text-secondary hover:bg-ui-tint"}`}><FolderOpen className="mr-1 inline size-3.5" />{t("mobileDebug.tree")}</button>
      </div>
      <div className="relative min-h-0 flex-1 overflow-hidden">
        {view === "preview" ? (
          <div className="flex h-full min-h-0 items-center justify-center p-2">
            <PhonePreview />
          </div>
        ) : (
          <MobileProjectFiles key={projectPath} projectPath={projectPath} />
        )}
      </div>
    </div>
  );
}
