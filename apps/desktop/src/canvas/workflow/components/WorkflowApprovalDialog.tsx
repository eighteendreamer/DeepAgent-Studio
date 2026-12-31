import { useTranslation } from "react-i18next";
import { ApprovalDialog } from "../../../components/ApprovalDialog";
import { Button } from "../../../components/shadcn/button";
import {
  Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter,
} from "../../../components/shadcn/dialog";
import { useCanvasStore } from "../store/canvasStore";
import { cancelWorkflow, respondWorkflowApproval } from "../utils/workflowExecutor";

/** Canvas 只展示/回答统一内核的请求，不拥有另一套审批策略。 */
export function WorkflowApprovalDialog() {
  const { t } = useTranslation();
  const view = useCanvasStore((state) => state.workflowApproval);
  const request = view?.requests[0] ?? null;
  return (
    <Dialog open={Boolean(request)}>
      <DialogContent className="wf-approval max-w-xl rounded-[24px] border border-[var(--wf-border)] bg-[var(--wf-panel)] text-white" backdropClassName="bg-black/[0.47]" zIndexClass="z-[11000]" closeOnBackdrop={false} closeOnEscape={false}>
        <DialogHeader className="pt-6 pb-[18px]">
          <div>
            <DialogTitle>{t("canvas.creativeNodes.approval")}</DialogTitle>
            <DialogDescription className="mt-1.5 leading-[18px]">{t("canvas.creativeNodes.approvalHint")}</DialogDescription>
          </div>
        </DialogHeader>
        <div className="space-y-3 overflow-y-auto px-6 pb-[18px]">
        <ApprovalDialog
          request={request}
          queueCount={view?.requests.length}
          disabled={view?.submitting}
          onApprove={(pending, scope) => { void respondWorkflowApproval(pending, true, scope); }}
          onReject={(pending) => { void respondWorkflowApproval(pending, false); }}
        />
        {view?.submitting && <p role="status" className="text-sm text-text-secondary">{t("canvas.creativeNodes.submitting")}</p>}
        {view?.error && <p role="alert" className="text-sm text-red-600">{view.error}</p>}
        </div>
        <DialogFooter className="mx-6 border-t border-[var(--wf-border)] px-0 pt-[18px] pb-6">
          <Button variant="outline" onClick={() => { void cancelWorkflow(); }}>{t("canvas.creativeNodes.cancelWorkflow")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
