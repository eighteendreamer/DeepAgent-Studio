import { useTranslation } from "react-i18next";
import { Button } from "../../../components/shadcn/button";
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from "../../../components/shadcn/item";
import type { CanvasMode, WorkflowPersistenceProblem } from "../utils/workflowPersistence";

interface Props {
  problems: WorkflowPersistenceProblem[];
  preserveAndReload: (mode: CanvasMode) => Promise<void>;
  retrySave: (mode: CanvasMode) => Promise<void>;
}

export function WorkflowPersistenceNotice({ problems, preserveAndReload, retrySave }: Props) {
  const { t } = useTranslation();
  if (!problems.length) return null;
  return (
    <div className="absolute left-1/2 top-16 z-[100] flex w-[min(680px,calc(100%-32px))] -translate-x-1/2 flex-col gap-2">
      {problems.map((problem) => (
        <Item key={problem.mode} role="alert" variant="outline" size="sm" className="flex-wrap border-amber-400/50 bg-elevated-bg text-text-base shadow-xl">
          <ItemContent>
            <ItemTitle>{t(problem.conflict ? "canvas.creativeNodes.conflict" : "canvas.creativeNodes.unsaved", {
              mode: t(problem.mode === "creative" ? "canvas.mode.creative" : "canvas.mode.professional"),
            })}</ItemTitle>
            <ItemDescription>{problem.messageKey ? t(problem.messageKey) : problem.message}</ItemDescription>
            {problem.conflict && <ItemDescription>{t("canvas.creativeNodes.conflictHint")}</ItemDescription>}
          </ItemContent>
          <ItemActions>
            <Button variant="secondary" size="sm" disabled={problem.recovering} onClick={() => {
              const action = problem.conflict ? preserveAndReload : retrySave;
              void action(problem.mode).catch((cause) => console.error("[canvas] 保存恢复失败:", cause));
            }}>
              {problem.recovering ? t("canvas.creativeNodes.copying") : problem.conflict ? t("canvas.creativeNodes.reload") : t("canvas.creativeNodes.retry")}
            </Button>
          </ItemActions>
        </Item>
      ))}
    </div>
  );
}
