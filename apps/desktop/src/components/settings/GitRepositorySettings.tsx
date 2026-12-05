import { useEffect, useRef, useState, type ReactNode } from "react";
import { getActiveProject, listProjects, gitProjectStatus, gitInitializeRepository } from "../../api";
import type { Project } from "../../types";
import { Button } from "../shadcn/button";
import { Select, SelectContent, SelectItem, SelectTrigger } from "../shadcn/select";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "../shadcn/dialog";
import { message } from "../message";

const SELECTION_KEY = "deepagent.git.settings.project.v1";

/** One selection/status boundary for repository-scoped settings. Selecting here
 * never changes the active chat project or launches an agent. */
export function GitRepositorySettings({ children }: { children: (path: string) => ReactNode }) {
  const [projects, setProjects] = useState<Project[]>([]);
  const [path, setPath] = useState("");
  const [state, setState] = useState<"loading" | "ready" | "empty" | "uninitialized" | "error">("loading");
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const generation = useRef(0);

  useEffect(() => {
    let disposed = false;
    Promise.all([listProjects(), getActiveProject()]).then(([items, active]) => {
      if (disposed) return;
      setProjects(items);
      let stored: string | null = null;
      try { stored = localStorage.getItem(SELECTION_KEY); } catch { /* selection is optional */ }
      const selected = items.find(item => item.path === stored)?.path
        || items.find(item => item.path === active)?.path || items[0]?.path || "";
      setPath(selected);
      if (!selected) setState("empty");
    }).catch(e => { if (!disposed) { setError(String(e)); setState("error"); } });
    return () => { disposed = true; };
  }, []);

  useEffect(() => {
    if (!path) return;
    const current = ++generation.current;
    setState("loading"); setError("");
    gitProjectStatus(path).then(status => {
      if (generation.current === current) setState(status.is_repo ? "ready" : "uninitialized");
    }).catch(e => {
      if (generation.current === current) { setError(String(e)); setState("error"); }
    });
    return () => { generation.current++; };
  }, [path, revision]);

  const select = (value: string) => {
    setConfirm(false); setPath(value);
    try { localStorage.setItem(SELECTION_KEY, value); } catch { /* optional preference */ }
  };
  return <div className="space-y-5">
    <div className="flex min-w-0 flex-wrap items-center gap-3">
      {projects.length > 0 && <Select value={path} onValueChange={select}>
        <SelectTrigger aria-label="Git 项目" className="w-full max-w-[360px]" disabled={busy}><span className="truncate">{projects.find(project => project.path === path)?.name || "选择项目"}</span></SelectTrigger>
        <SelectContent>{projects.map(project => <SelectItem key={project.path} value={project.path}>{project.name}</SelectItem>)}</SelectContent>
      </Select>}
      <Button size="sm" variant="ghost" disabled={!path || busy} onClick={() => setRevision(value => value + 1)}>刷新仓库</Button>
    </div>
    {path && <div className="truncate text-xs text-text-secondary">{path}</div>}
    {state === "loading" && <p role="status" className="text-sm text-text-secondary">正在读取仓库…</p>}
    {state === "empty" && <p className="text-sm text-text-secondary">请先在工作台打开项目目录</p>}
    {state === "error" && <p role="alert" className="break-words text-sm text-red-600">{error}</p>}
    {state === "uninitialized" && <div className="flex items-center justify-between gap-4 border-y border-border-theme py-4">
      <span className="text-sm text-text-base">此目录尚未初始化 Git</span>
      <Button size="sm" disabled={busy} onClick={() => setConfirm(true)}>初始化仓库</Button>
    </div>}
    {state === "ready" && <div key={path}>{children(path)}</div>}
    <Dialog open={confirm} onOpenChange={value => { if (!busy) setConfirm(value); }}>
      <DialogContent><DialogHeader><DialogTitle>初始化 Git 仓库</DialogTitle><DialogDescription className="break-all">{path}</DialogDescription></DialogHeader>
        <DialogFooter><Button variant="outline" disabled={busy} onClick={() => setConfirm(false)}>取消</Button>
          <Button disabled={busy} onClick={async () => {
            setBusy(true);
            try { await gitInitializeRepository(path); setConfirm(false); setRevision(value => value + 1); message.success("仓库已初始化"); }
            catch (e) { message.error(String(e)); }
            finally { setBusy(false); }
          }}>确认初始化</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  </div>;
}
