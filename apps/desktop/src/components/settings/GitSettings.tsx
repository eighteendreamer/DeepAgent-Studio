import { useEffect, useState } from "react";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Textarea } from "../shadcn/textarea";
import { Switch } from "../shadcn/switch";
import { message } from "../message";
import { GitIdentitySettings } from "./GitIdentitySettings";
import { getGitUiSettings, loadGitUiSettings, saveGitUiSettings, type GitUiSettings } from "../git/gitSettings";

export function GitSettings() {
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
    try { setSettings(await saveGitUiSettings(settings)); setDirty(false); message.success("Git 偏好已保存"); }
    catch (error) { message.error("保存失败：" + String(error)); }
    finally { setSaving(false); }
  };
  return <div className="preference-block">
    <h1 className="text-2xl font-semibold text-text-base">Git</h1>
    {error && <p role="alert" className="text-sm text-red-600">{error}</p>}
    <fieldset disabled={loading || saving || Boolean(error)} className="min-w-0 space-y-5">
        <GitIdentitySettings value={settings.identity ?? { name: "", email: "" }} onChange={identity => update({ identity })} dirty={dirty} />
        <section>
          <h2 className="preference-heading mb-3">提交与推送</h2>
          <div className="preference-card">
            <div className="flex items-center justify-between gap-4 py-3.5"><label htmlFor="git-branch-prefix" className="text-sm font-medium">分支前缀</label>
              <Input id="git-branch-prefix" aria-label="分支前缀" value={settings.branchPrefix} onChange={e => update({ branchPrefix: e.target.value })} className="h-10 w-[210px] max-w-[60%] rounded-xl" placeholder="deepagent/" /></div>
            <div className="flex items-center justify-between gap-4 py-3.5"><label htmlFor="git-confirm-push" className="text-sm font-medium">推送前确认</label>
              <Switch id="git-confirm-push" aria-label="推送前确认" checked={settings.confirmBeforePush} onCheckedChange={value => update({ confirmBeforePush: value })} /></div>
            <div className="flex items-center justify-between gap-4 py-3.5"><label htmlFor="git-stage-all" className="text-sm font-medium">批量提交自动暂存</label>
              <Switch id="git-stage-all" aria-label="批量提交自动暂存" checked={settings.batchStageAll} onCheckedChange={value => update({ batchStageAll: value })} /></div>
          </div>
        </section>
        <div className="rounded-xl border border-border-theme p-5">
          <label htmlFor="git-commit-instructions" className="block mb-3.5 text-base font-bold">提交说明偏好</label>
          <Textarea id="git-commit-instructions" aria-label="提交说明偏好" maxLength={4000} rows={3} value={settings.commitInstructions} onChange={e => update({ commitInstructions: e.target.value })} className="min-h-[94px] resize-y rounded-[14px] p-4" placeholder="例如：提交信息使用中文" />
        </div>
        <div className="flex justify-end"><Button className="h-9 rounded-full px-4" disabled={!dirty} onClick={() => void save()}>保存偏好</Button></div>
    </fieldset>
  </div>;
}
