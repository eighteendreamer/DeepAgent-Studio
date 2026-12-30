import { useEffect, useState } from "react";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Textarea } from "../shadcn/textarea";
import { Switch } from "../shadcn/switch";
import { message } from "../message";
import { GitIdentitySettings } from "./GitIdentitySettings";
import { useTranslation } from "react-i18next";
import { getGitUiSettings, loadGitUiSettings, saveGitUiSettings, type GitUiSettings } from "../git/gitSettings";

export function GitSettings() {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<GitUiSettings>(getGitUiSettings);
  const [dirty, setDirty] = useState(false);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    loadGitUiSettings().then(value => { if (active) setSettings(value); })
      .catch(e => { if (active) setError(String(e)); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, []);
  const update = (patch: Partial<GitUiSettings>) => {
    setSettings(current => ({ ...current, ...patch })); setDirty(true);
  };
  const save = async () => {
    setSaving(true);
    try { setSettings(await saveGitUiSettings(settings)); setDirty(false); message.success(t("gitSettings.saved")); }
    catch (error) { message.error(t("common.saveFailed", { error: String(error) })); }
    finally { setSaving(false); }
  };
  return <div className="preference-block">
    <h1 className="text-2xl font-semibold text-text-base">Git</h1>
    {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
    <fieldset disabled={loading || saving || Boolean(error)} className="min-w-0 space-y-5">
        <GitIdentitySettings value={settings.identity ?? { name: "", email: "" }} onChange={identity => update({ identity })} dirty={dirty} />
        <section>
          <h2 className="preference-heading mb-3">{t("gitSettings.commitAndPush")}</h2>
          <div className="preference-card">
            <div className="flex items-center justify-between gap-4 py-3.5"><label htmlFor="git-branch-prefix" className="text-sm font-medium">{t("gitSettings.branchPrefix")}</label>
              <Input id="git-branch-prefix" aria-label={t("gitSettings.branchPrefix")} value={settings.branchPrefix} onChange={e => update({ branchPrefix: e.target.value })} className="h-10 w-[210px] max-w-[60%] rounded-xl" placeholder="deepagent/" /></div>
            <div className="flex items-center justify-between gap-4 py-3.5"><label htmlFor="git-confirm-push" className="text-sm font-medium">{t("gitSettings.confirmPush")}</label>
              <Switch id="git-confirm-push" aria-label={t("gitSettings.confirmPush")} checked={settings.confirmBeforePush} onCheckedChange={value => update({ confirmBeforePush: value })} /></div>
            <div className="flex items-center justify-between gap-4 py-3.5"><label htmlFor="git-stage-all" className="text-sm font-medium">{t("gitSettings.stageAll")}</label>
              <Switch id="git-stage-all" aria-label={t("gitSettings.stageAll")} checked={settings.batchStageAll} onCheckedChange={value => update({ batchStageAll: value })} /></div>
          </div>
        </section>
        <div className="rounded-xl border border-border-theme p-5">
          <label htmlFor="git-commit-instructions" className="block mb-3.5 text-base font-bold">{t("gitSettings.commitInstructions")}</label>
          <Textarea id="git-commit-instructions" aria-label={t("gitSettings.commitInstructions")} maxLength={4000} rows={3} value={settings.commitInstructions} onChange={e => update({ commitInstructions: e.target.value })} className="min-h-[94px] resize-y rounded-[14px] p-4" placeholder={t("gitSettings.commitInstructionsPlaceholder")} />
        </div>
        <div className="flex justify-end"><Button className="h-9 rounded-full px-4" disabled={!dirty} onClick={() => void save()}>{t("gitSettings.save")}</Button></div>
    </fieldset>
  </div>;
}
