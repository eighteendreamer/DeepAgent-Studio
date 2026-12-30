import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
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
  gitLoading?: boolean;
  gitError?: string | null;
  onOpenChanges?: () => void;
  changesOpen?: boolean;
}

const triggerClass = "h-8 gap-1.5 rounded-none px-2 text-[11px] font-normal text-text-secondary hover:bg-hover-bg data-[popup-open]:bg-hover-bg data-[popup-open]:text-text-base sm:gap-2 sm:px-3 sm:text-[12px]";

/** Presentation only: data is supplied by the chat view, never fetched here. */
export function ComposerActivityBar({ runActive, todos, changes, gitLoading = false, gitError, onOpenChanges, changesOpen = false }: Props) {
  const { t } = useTranslation();
  const barRef = useRef<HTMLDivElement>(null);
  const todoButton = useRef<HTMLButtonElement>(null);
  const [active, setActive] = useState<"todos" | null>(null);
  const completed = todos.filter((todo) => todo.status === "completed").length;
  const additions = changes.reduce((sum, file) => sum + (file.statsAvailable === true ? file.additions : 0), 0);
  const deletions = changes.reduce((sum, file) => sum + (file.statsAvailable === true ? file.deletions : 0), 0);
  const unknownStats = changes.filter((file) => file.statsAvailable !== true).length;
  const allStatsUnknown = changes.length > 0 && unknownStats === changes.length;
  const showChanges = runActive && changes.length > 0;
  const showTodos = runActive && todos.length > 0;
  useEffect(() => {
    if (active === "todos" && !showTodos) setActive(null);
  }, [active, showTodos, showChanges]);
  if (!showTodos && !showChanges) return null;

  return (
    <div className="mb-2.5 flex justify-center">
      <div ref={barRef} role="group" aria-label={t("composer.activity.ariaLabel")} className="flex max-w-full items-center overflow-hidden rounded-full border border-border-theme bg-elevated-bg shadow-[0_2px_8px_rgb(0,0,0,0.035)]">
        {showTodos && <Popover open={active === "todos"} onOpenChange={(open) => setActive((current) => open ? "todos" : current === "todos" ? null : current)}>
          <PopoverTrigger ref={todoButton} render={<Button variant="ghost" className={triggerClass} />} aria-label={t("composer.activity.todoAria", { completed, total: todos.length })}>
            <ListTodo size={13} className="hidden sm:block" />
            <span>{t("composer.activity.todo")} <span className="ml-1 tabular-nums">{completed}/{todos.length}</span></span>
            <ChevronUp size={12} className="hidden opacity-60 sm:block" />
          </PopoverTrigger>
          <PopoverContent motionTone="compact" liquidFrom={todoButton} side="top" anchor={barRef} className="w-[460px] max-w-[calc(100vw-32px)] overflow-hidden">
            <PopoverTitle className="sr-only">{t("composer.activity.todoList")}</PopoverTitle>
            <div className="max-h-[min(340px,calc(100dvh-280px))] overflow-y-auto overscroll-contain p-1.5">
              <ItemGroup aria-label={t("composer.activity.todoList")}>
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
                    {todo.status === "in_progress" && <ItemActions className="text-[10px] text-blue-500">{t("composer.activity.inProgress")}</ItemActions>}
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
          aria-label={gitError ? t("composer.activity.changeReadFailed") : allStatsUnknown
            ? t("composer.activity.changeAllUnknownAria", { count: changes.length })
            : t("composer.activity.changeAria", { count: changes.length, additions, deletions, unknown: unknownStats > 0 ? ` · ${t("composer.activity.partialUnknown")}` : "" })}>
          {gitLoading ? <LoaderCircle size={13} className="animate-spin" /> : <GitCompareArrows size={13} className="hidden sm:block" />}
          <span className="whitespace-nowrap">{gitError ? t("composer.activity.changeReadFailedShort") : changes.length ? t("composer.activity.changeCount", { count: changes.length }) : t("composer.activity.changes")}</span>
          {!gitError && <>
            {!allStatsUnknown && changes.length > 0 && <>
              <span className="tabular-nums text-green-600">+{additions}</span>
              <span className="tabular-nums text-red-500">−{deletions}</span>
            </>}
            {unknownStats > 0 && <span className="text-[10px]">{allStatsUnknown ? t("composer.activity.allUnknown") : t("composer.activity.partialUnknown")}</span>}
          </>}
        </Button>}
      </div>
    </div>
  );
}
