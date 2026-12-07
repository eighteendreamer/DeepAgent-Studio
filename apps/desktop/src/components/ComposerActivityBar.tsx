import { useEffect, useRef, useState } from "react";
import { CheckCircle2, ChevronUp, Circle, GitCompareArrows, ListTodo, LoaderCircle } from "lucide-react";
import { Button } from "./shadcn/button";
import { Item, ItemActions, ItemContent, ItemGroup, ItemMedia, ItemTitle } from "./shadcn/item";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "./shadcn/popover";
import { cn } from "./shadcn/utils";

export interface ComposerTodo {
  id: string;
  text: string;
  status: "pending" | "in_progress" | "completed";
}

export interface ComposerFileChange {
  path: string;
  additions: number;
  deletions: number;
  statsAvailable?: boolean;
}

interface Props {
  runActive: boolean;
  todos: ComposerTodo[];
  changes: ComposerFileChange[];
  gitAvailable?: boolean;
  gitLoading?: boolean;
  gitError?: string | null;
  onOpenChanges?: () => void;
  changesOpen?: boolean;
  changesAvailable?: boolean;
}

const triggerClass = "h-8 gap-1.5 rounded-none px-2 text-[11px] font-normal text-text-secondary hover:bg-hover-bg data-[popup-open]:bg-hover-bg data-[popup-open]:text-text-base sm:gap-2 sm:px-3 sm:text-[12px]";

/** Presentation only: data is supplied by the chat view, never fetched here. */
export function ComposerActivityBar({ runActive, todos, changes, gitAvailable = false, gitLoading = false, gitError, onOpenChanges, changesOpen = false, changesAvailable = false }: Props) {
  const barRef = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState<"todos" | null>(null);
  const completed = todos.filter((todo) => todo.status === "completed").length;
  const additions = changes.reduce((sum, file) => sum + (file.statsAvailable === true ? file.additions : 0), 0);
  const deletions = changes.reduce((sum, file) => sum + (file.statsAvailable === true ? file.deletions : 0), 0);
  const unknownStats = changes.filter((file) => file.statsAvailable !== true).length;
  const allStatsUnknown = changes.length > 0 && unknownStats === changes.length;
  const showChanges = runActive && (changesAvailable || (gitAvailable && changes.length > 0) || !!gitError);
  const showTodos = runActive && todos.length > 0;
  useEffect(() => {
    if (active === "todos" && !showTodos) setActive(null);
  }, [active, showTodos, showChanges]);
  if (!showTodos && !showChanges) return null;

  return (
    <div className="mb-2.5 flex justify-center">
      <div ref={barRef} role="group" aria-label="任务进度与文件变更" className="flex max-w-full items-center overflow-hidden rounded-full border border-border-theme bg-elevated-bg shadow-[0_2px_8px_rgb(0,0,0,0.035)]">
        {showTodos && <Popover open={active === "todos"} onOpenChange={(open) => setActive((current) => open ? "todos" : current === "todos" ? null : current)}>
          <PopoverTrigger render={<Button variant="ghost" className={triggerClass} />} aria-label={`待办，已完成 ${completed} 项，共 ${todos.length} 项`}>
            <ListTodo size={13} className="hidden sm:block" />
            <span>待办 <span className="ml-1 tabular-nums">{completed}/{todos.length}</span></span>
            <ChevronUp size={12} className={cn("hidden opacity-60 transition-transform sm:block", active === "todos" && "rotate-180")} />
          </PopoverTrigger>
          <PopoverContent motionTone="compact" side="top" anchor={barRef} className="w-[460px] max-w-[calc(100vw-32px)] overflow-hidden">
            <PopoverTitle className="sr-only">待办清单</PopoverTitle>
            <div className="max-h-[min(340px,calc(100dvh-280px))] overflow-y-auto overscroll-contain p-1.5">
              <ItemGroup aria-label="待办清单">
                {todos.map((todo) => (
                  <Item key={todo.id} size="sm" variant={todo.status === "in_progress" ? "muted" : "default"}>
                    <ItemMedia className="self-start pt-0.5">
                      {todo.status === "completed" ? <CheckCircle2 size={15} className="text-green-600" />
                        : todo.status === "in_progress" ? <LoaderCircle size={15} className="animate-spin text-blue-500" />
                        : <Circle size={15} className="text-text-secondary/45" />}
                    </ItemMedia>
                    <ItemContent>
                      <ItemTitle className={cn("font-normal", todo.status === "completed" && "text-text-secondary line-through decoration-text-secondary/40")}>{todo.text}</ItemTitle>
                    </ItemContent>
                    {todo.status === "in_progress" && <ItemActions className="text-[10px] text-blue-500">进行中</ItemActions>}
                  </Item>
                ))}
              </ItemGroup>
            </div>
          </PopoverContent>
        </Popover>}
        {showTodos && showChanges && <div className="h-4 w-px bg-border-theme" aria-hidden="true" />}
        {showChanges && <Button variant="ghost" className={triggerClass}
          data-composer-changes aria-expanded={changesOpen}
          onClick={() => { setActive(null); onOpenChanges?.(); }}
          aria-label={gitError ? "变更读取失败，打开工作区重试" : allStatsUnknown ? `变更，${changes.length} 个文件，行数未统计` : `变更，${changes.length} 个文件，新增 ${additions} 行，删除 ${deletions} 行${unknownStats ? "，部分未统计" : ""}`}>
          {gitLoading ? <LoaderCircle size={13} className="animate-spin" /> : <GitCompareArrows size={13} className="hidden sm:block" />}
          <span className="whitespace-nowrap">{gitError ? "变更读取失败" : changes.length ? `${changes.length} 个文件变更` : "变更"}</span>
          {!gitError && <>
            {!allStatsUnknown && changes.length > 0 && <>
              <span className="tabular-nums text-green-600">+{additions}</span>
              <span className="tabular-nums text-red-500">−{deletions}</span>
            </>}
            {unknownStats > 0 && <span className="text-[10px]">{allStatsUnknown ? "未统计行数" : "部分未统计"}</span>}
          </>}
        </Button>}
      </div>
    </div>
  );
}
