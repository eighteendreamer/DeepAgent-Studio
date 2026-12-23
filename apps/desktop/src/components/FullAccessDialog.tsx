import { AlertDialog } from "@base-ui/react/alert-dialog";
import { CircleAlert } from "lucide-react";
import { useContext, useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";
import { Panel } from "./ui/Panel";
import { SurfaceVisibility } from "./ui/SurfaceVisibility";
import { cn } from "./shadcn/utils";

type Props = {
  triggerRef: RefObject<HTMLButtonElement | null>;
  saving: boolean;
  failed: boolean;
  onCancel: () => void;
  onConfirm: () => void;
};

const fadeIn = "transition-opacity duration-[120ms] ease-out data-[starting-style]:opacity-0 motion-reduce:transition-none [[data-reduce-motion=true]_&]:transition-none";

export function FullAccessDialog({ triggerRef, saving, failed, onCancel, onConfirm }: Props) {
  const { t } = useTranslation();
  const visible = useContext(SurfaceVisibility);
  const cancel = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!visible) onCancel();
  }, [visible, onCancel]);

  useLayoutEffect(() => {
    if (failed) cancel.current?.focus({ preventScroll: true });
  }, [failed]);

  return (
    <AlertDialog.Root open={visible} onOpenChange={open => { if (!open && !saving) onCancel(); }}>
      <AlertDialog.Portal data-modal-layer="" className="fixed inset-0 z-[200] flex items-center justify-center px-4">
        <AlertDialog.Backdrop className={cn("absolute inset-0 bg-black/[0.22] dark:bg-black/60", fadeIn)} />
        <AlertDialog.Popup
          render={<Panel menu={false} data-app-surface="dialog" />}
          initialFocus={cancel}
          finalFocus={visible && triggerRef}
          aria-modal="true"
          aria-busy={saving}
          className={cn("relative max-h-[88vh] w-full max-w-[440px] overflow-y-auto p-6 outline-none [--ui-dialog-radius:20px]", fadeIn)}
        >
          <AlertDialog.Title className="flex items-center gap-2.5 text-[18px] font-semibold leading-6 text-text-base">
            <CircleAlert aria-hidden="true" size={20} strokeWidth={1.8} className="shrink-0 text-[color:var(--theme-warning-text)]" />
            {t("composer.fullAccessTitle")}
          </AlertDialog.Title>
          <AlertDialog.Description className="mt-3 text-sm leading-[22px] text-text-secondary">
            {t("composer.fullWarning")}
          </AlertDialog.Description>
          {failed && <p role="alert" className="mt-3 text-[13px] text-red-600 dark:text-red-400">{t("composer.approvalSwitchFailed")}</p>}
          <div className="mt-6 flex flex-wrap justify-end gap-2">
            <AlertDialog.Close ref={cancel} disabled={saving} render={<Button variant="secondary" className="rounded-xl" />}>
              {t("composer.editCancel")}
            </AlertDialog.Close>
            {/* Keep a tab stop while the request is pending, without allowing another write. */}
            <Button aria-disabled={saving || undefined} aria-busy={saving}
              className="rounded-xl dark:bg-[#0868cc] dark:text-[#fcfcfc] aria-disabled:pointer-events-none aria-disabled:opacity-50"
              data-confirm-full-access onClick={saving ? undefined : onConfirm}>
              {t("composer.confirmFull")}
            </Button>
          </div>
        </AlertDialog.Popup>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
