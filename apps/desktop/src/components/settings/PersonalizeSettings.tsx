import { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import {
  getPersonalization, getWelcomeName, isTauri, resetConversationMemories,
  setWelcomeName, updatePersonalization, type PersonalizationSettings,
} from "../../api";
import { Button } from "../shadcn/button";
import { Textarea } from "../shadcn/textarea";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { ToggleSwitch } from "../ui/ToggleSwitch";

export function PersonalizeSettings() {
  const { t } = useTranslation();
  const [customInstruction, setCustomInstruction] = useState("");
  const [instructionSave, setInstructionSave] = useState<
    { status: "idle" | "saving" | "saved" } | { status: "error"; reason: string }
  >({ status: "idle" });
  const [personalization, setPersonalization] = useState<PersonalizationSettings | null>(null);
  const [working, setWorking] = useState(false);
  const [resetOpen, setResetOpen] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [userName, setUserName] = useState(() => localStorage.getItem("userName") || "");
  const [savedUserName, setSavedUserName] = useState(() => localStorage.getItem("userName") || "");
  const [isSavingUserName, setIsSavingUserName] = useState(false);

  useEffect(() => {
    let active = true;
    const legacyName = localStorage.getItem("userName")?.trim() || "";

    getPersonalization()
      .then((settings) => {
        if (!active) return;
        setPersonalization(settings);
        setCustomInstruction(settings.custom_instructions);
      })
      .catch((cause) => { if (active) setError(String(cause)); });

    getWelcomeName()
      .then(async (storedName) => {
        if (!active) return;
        const databaseName = storedName.trim();
        if (databaseName) {
          setUserName(databaseName);
          setSavedUserName(databaseName);
          if (isTauri()) localStorage.removeItem("userName");
          return;
        }

        // Migrate names saved by the previous localStorage implementation.
        if (legacyName) {
          const migratedName = await setWelcomeName(legacyName);
          if (!active) return;
          setUserName(migratedName);
          setSavedUserName(migratedName);
          if (isTauri()) localStorage.removeItem("userName");
        }
      })
      .catch((error) => console.error("failed to load welcome name:", error));

    return () => {
      active = false;
    };
  }, []);

  const normalizedUserName = userName.trim();
  const canSaveUserName = normalizedUserName !== "" && normalizedUserName !== savedUserName;

  const saveUserName = async () => {
    if (!canSaveUserName || isSavingUserName) return;
    setIsSavingUserName(true);
    try {
      const persistedName = await setWelcomeName(normalizedUserName);
      setUserName(persistedName);
      setSavedUserName(persistedName);
      if (isTauri()) localStorage.removeItem("userName");
    } catch (error) {
      console.error("failed to save welcome name:", error);
    } finally {
      setIsSavingUserName(false);
    }
  };

  const savePersonalization = async (patch: Partial<PersonalizationSettings>) => {
    const savesInstructions = patch.custom_instructions !== undefined;
    if (savesInstructions) setInstructionSave({ status: "saving" });
    setWorking(true);
    setError("");
    setNotice("");
    try {
      const saved = await updatePersonalization(patch);
      setPersonalization(saved);
      if (savesInstructions) {
        setCustomInstruction(saved.custom_instructions);
        setInstructionSave({ status: "saved" });
      }
    } catch (cause) {
      if (savesInstructions) {
        setInstructionSave({ status: "error", reason: cause instanceof Error ? cause.message : String(cause) });
      } else {
        setError(String(cause));
      }
    } finally {
      setWorking(false);
    }
  };

  const resetMemory = async () => {
    setWorking(true);
    setError("");
    setNotice("");
    try {
      const count = await resetConversationMemories();
      setResetOpen(false);
      setNotice(t("settings.personalize.resetDone", { count }));
    } catch (cause) {
      setError(String(cause));
      setResetOpen(false);
    } finally {
      setWorking(false);
    }
  };

  return (
    <>
      <div className="mb-10">
        <h1 className="text-2xl font-semibold text-text-base">{t("settings.personalize.title")}</h1>
      </div>
      {/* Section: Welcome message */}
      <div className="mb-8 max-w-[700px]">
        <div className="mb-2">
          <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.personalize.greeting")}</div>
          <div className="text-[12px] text-text-secondary">{t("settings.personalize.greetingDesc")}</div>
        </div>

        <div className="border border-border-theme rounded-xl bg-white shadow-[0_1px_2px_rgb(0,0,0,0.02)] p-4 flex items-center gap-3">
          <div className="min-w-0 flex-1 flex items-center border border-border-theme rounded-lg overflow-hidden bg-white focus-within:border-gray-400 transition-colors">
            <span className="shrink-0 px-3 py-2 bg-gray-50 border-r border-border-theme text-[13px] text-text-secondary">
              {t("settings.personalize.greetingPrefix")}
            </span>
            <input
              type="text"
              value={userName}
              maxLength={32}
              placeholder={t("settings.personalize.greetingPlaceholder")}
              aria-label={t("settings.personalize.greetingPlaceholder")}
              onChange={(e) => setUserName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void saveUserName();
              }}
              className="min-w-0 flex-1 px-3 py-2 text-[13px] text-text-base bg-transparent outline-none placeholder:text-gray-400"
            />
          </div>
          <button
            type="button"
            onClick={() => void saveUserName()}
            disabled={!canSaveUserName || isSavingUserName}
            className={`shrink-0 px-4 py-2 rounded-md text-[13px] font-medium transition-colors ${canSaveUserName && !isSavingUserName ? 'bg-blue-500 text-white hover:bg-blue-600 shadow-sm' : 'bg-gray-200 text-gray-400 cursor-not-allowed'}`}
          >
            {t("settings.personalize.save")}
          </button>
        </div>
      </div>

      {error && <p role="alert" className="mb-4 text-sm text-red-600">{error}</p>}
      {notice && <p role="status" className="mb-4 text-sm text-text-secondary">{notice}</p>}
      {/* Section: 自定义指令 */}
      <div className="mb-12 max-w-[700px]">
        <div className="mb-2">
          <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.personalize.customInstructions")}</div>
          <div className="text-[12px] text-text-secondary">
            {t("settings.personalize.customInstructionsDesc")}
          </div>
        </div>
        
        <div className="border border-border-theme rounded-xl overflow-hidden bg-white shadow-[0_1px_2px_rgb(0,0,0,0.02)] flex flex-col">
          <Textarea
            className="w-full h-[300px] p-4 resize-none border-0"
            aria-label={t("settings.personalize.customInstructions")}
            placeholder={t("settings.personalize.customInstructionsPlaceholder")}
            value={customInstruction}
            disabled={!personalization || working}
            onChange={(e) => {
              setCustomInstruction(e.target.value);
              setInstructionSave({ status: "idle" });
            }}
          />
        </div>
        <div className="mt-3 flex items-center justify-end gap-3">
          <span role="status" className="text-[13px] text-text-secondary">
            {instructionSave.status === "saved" && t("settings.personalize.instructionsSaved")}
          </span>
          {instructionSave.status === "error" && (
            <span role="alert" className="min-w-0 break-words text-[13px] text-red-600 dark:text-red-400">
              {t("settings.personalize.instructionsSaveFailed", { reason: instructionSave.reason })}
            </span>
          )}
          <Button
            className="shrink-0"
            disabled={!personalization || working || customInstruction.trim() === personalization.custom_instructions}
            onClick={() => void savePersonalization({ custom_instructions: customInstruction })}
          >
            {instructionSave.status === "saving"
              ? t("settings.personalize.instructionsSaving")
              : t("settings.personalize.save")}
          </Button>
        </div>
      </div>

      {/* Section: 记忆（实验性） */}
      <div className="mb-12 max-w-[700px]">
        <div className="mb-4">
          <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.personalize.memory")}</div>
          <div className="text-[12px] text-text-secondary">
            {t("settings.personalize.memoryDesc")}
          </div>
        </div>
        
        <div className="border border-border-theme rounded-xl overflow-hidden shadow-[0_1px_2px_rgb(0,0,0,0.02)] bg-white">
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.personalize.enableMemory")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.personalize.enableMemoryDesc")}</div>
            </div>
            <ToggleSwitch
              aria-label={t("settings.personalize.enableMemory")}
              checked={personalization?.memory_enabled ?? false}
              disabled={!personalization || working}
              onChange={() => void savePersonalization({ memory_enabled: !personalization?.memory_enabled })}
            />
          </div>
          
          <div className="flex items-center justify-between p-4 border-b border-border-theme">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.personalize.skipToolMemory")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.personalize.skipToolMemoryDesc")}</div>
            </div>
            <ToggleSwitch
              aria-label={t("settings.personalize.skipToolMemory")}
              checked={personalization?.skip_tool_memory ?? false}
              disabled={!personalization?.memory_enabled || working}
              onChange={() => void savePersonalization({ skip_tool_memory: !personalization?.skip_tool_memory })}
            />
          </div>
          
          <div className="flex items-center justify-between p-4">
            <div>
              <div className="text-[14px] font-medium text-text-base mb-1">{t("settings.personalize.resetMemory")}</div>
              <div className="text-[12px] text-text-secondary">{t("settings.personalize.resetMemoryDesc")}</div>
            </div>
            <Button variant="outline" className="text-red-600" disabled={!personalization || working} onClick={() => setResetOpen(true)}>
              {t("settings.personalize.reset")}
            </Button>
          </div>
        </div>
      </div>
      <Dialog open={resetOpen} onOpenChange={(open) => { if (!working) setResetOpen(open); }}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{t("settings.personalize.resetMemory")}</DialogTitle>
            <DialogDescription>{t("settings.personalize.resetMemoryDesc")}</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" disabled={working} onClick={() => setResetOpen(false)}>{t("settings.personalize.cancelReset")}</Button>
            <Button variant="destructive" disabled={working} onClick={() => void resetMemory()}>{t("settings.personalize.reset")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
