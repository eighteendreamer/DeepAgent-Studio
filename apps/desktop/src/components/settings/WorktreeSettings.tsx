import { GitRepositorySettings } from "./GitRepositorySettings";
import { GitIntegrationSettings } from "./GitIntegrationSettings";
import { useEffect, useState } from "react";
import { gitWorktrees } from "../../api";
import type { GitWorktree } from "../../types";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../shadcn/arc/tabs";
import { Button } from "../shadcn/button";

export function WorktreeSettings() {
  return <div className="max-w-[760px] space-y-6">
    <h1 className="text-2xl font-semibold text-text-base">工作树</h1>
    <GitRepositorySettings>{path => <Tabs defaultValue="integration">
      <TabsList aria-label="工作树管理"><TabsTrigger value="integration">合并队列</TabsTrigger><TabsTrigger value="directories">隔离目录</TabsTrigger></TabsList>
      <TabsContent value="integration" className="mt-5"><GitIntegrationSettings path={path} /></TabsContent>
      <TabsContent value="directories" className="mt-5"><WorktreeDirectories path={path} /></TabsContent>
    </Tabs>}</GitRepositorySettings>
  </div>;
}

function WorktreeDirectories({ path }: { path: string }) {
  const [rows, setRows] = useState<GitWorktree[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(true);
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    let disposed = false;
    setBusy(true); setError("");
    gitWorktrees(path).then(value => { if (!disposed) setRows(value); })
      .catch(e => { if (!disposed) setError(String(e)); })
      .finally(() => { if (!disposed) setBusy(false); });
    return () => { disposed = true; };
  }, [path, revision]);
  return <section aria-label="隔离目录" className="space-y-3">
    <div className="flex justify-end"><Button size="sm" variant="ghost" disabled={busy} onClick={() => setRevision(value => value + 1)}>刷新目录</Button></div>
    {busy && <p role="status" className="text-sm text-text-secondary">正在读取目录…</p>}
    {error && <p role="alert" className="break-words text-sm text-red-600">{error}</p>}
    <div className="max-h-[420px] divide-y divide-border-theme overflow-y-auto border-y border-border-theme">{rows.map(row => <div key={row.path} className="min-w-0 space-y-1 py-3">
      <div className="flex items-center justify-between gap-3 text-sm"><span className="truncate font-medium">{row.branch?.replace(/^refs\/heads\//, "") || "独立工作树"}</span><span className="shrink-0 font-mono text-xs text-text-secondary">{row.head?.slice(0, 8)}</span></div>
      <div className="truncate text-xs text-text-secondary">{row.path}</div>
    </div>)}</div>
    {!busy && !error && rows.length === 0 && <p className="text-sm text-text-secondary">暂无工作树</p>}
  </section>;
}
