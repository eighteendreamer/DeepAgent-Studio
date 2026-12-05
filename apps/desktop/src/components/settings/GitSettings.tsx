import { useState } from "react";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Textarea } from "../shadcn/textarea";
import { Switch } from "../shadcn/switch";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "../shadcn/arc/tabs";
import { message } from "../message";
import { GitConnectionSettings } from "./GitConnectionSettings";
import { GitRepositorySettings } from "./GitRepositorySettings";
import { getGitUiSettings, saveGitUiSettings, type GitUiSettings } from "../git/gitSettings";

export function GitSettings() {
  const [settings, setSettings] = useState<GitUiSettings>(getGitUiSettings);
  const [dirty, setDirty] = useState(false);
  const update = (patch: Partial<GitUiSettings>) => {
    setSettings(current => ({ ...current, ...patch })); setDirty(true);
  };
  const save = () => {
    try { setSettings(saveGitUiSettings(settings)); setDirty(false); message.success("Git 偏好已保存"); }
    catch (error) { message.error("保存失败：" + String(error)); }
  };
  return <div className="max-w-[760px] space-y-6">
    <h1 className="text-2xl font-semibold text-text-base">Git</h1>
    <Tabs defaultValue="general">
      <TabsList aria-label="Git 设置"><TabsTrigger value="general">常规</TabsTrigger><TabsTrigger value="credentials">身份与凭据</TabsTrigger></TabsList>
      <TabsContent value="general" className="mt-6 space-y-5">
        <div className="divide-y divide-border-theme border-y border-border-theme">
          <div className="flex items-center justify-between gap-4 py-4"><label htmlFor="git-branch-prefix" className="text-sm font-medium">分支前缀</label>
            <Input id="git-branch-prefix" aria-label="分支前缀" value={settings.branchPrefix} onChange={e => update({ branchPrefix: e.target.value })} className="w-[220px] max-w-[60%]" placeholder="deepagent/" /></div>
          <div className="flex items-center justify-between gap-4 py-4"><label htmlFor="git-confirm-push" className="text-sm font-medium">推送前确认</label>
            <Switch id="git-confirm-push" aria-label="推送前确认" checked={settings.confirmBeforePush} onCheckedChange={value => update({ confirmBeforePush: value })} /></div>
          <div className="flex items-center justify-between gap-4 py-4"><label htmlFor="git-stage-all" className="text-sm font-medium">批量提交自动暂存</label>
            <Switch id="git-stage-all" aria-label="批量提交自动暂存" checked={settings.batchStageAll} onCheckedChange={value => update({ batchStageAll: value })} /></div>
          <div className="space-y-3 py-4"><label htmlFor="git-commit-instructions" className="text-sm font-medium">提交说明偏好</label>
            <Textarea id="git-commit-instructions" aria-label="提交说明偏好" maxLength={4000} rows={3} value={settings.commitInstructions} onChange={e => update({ commitInstructions: e.target.value })} className="min-h-[88px] resize-y" placeholder="例如：提交信息使用中文" /></div>
        </div>
        <div className="flex justify-end"><Button disabled={!dirty} onClick={save}>保存偏好</Button></div>
      </TabsContent>
      <TabsContent value="credentials" className="mt-6"><GitRepositorySettings>{path => <GitConnectionSettings path={path} />}</GitRepositorySettings></TabsContent>
    </Tabs>
  </div>;
}
