import { HoverInfo } from "./ui/HoverInfo";
import { MenuTriggerOpenContext } from "./ui/MorphPanelLayoutContext";
import { Plus, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";

export const composerActionIconProps = { size: 16, strokeWidth: 1.8 } as const;

type Props = {
  open: boolean;
  panelId: string;
  onClick: () => void;
};

export function ComposerAttachButton({ open, panelId, onClick }: Props) {
  const { t } = useTranslation();
  const Icon = open ? X : Plus;

  return (
    <MenuTriggerOpenContext.Provider value={open}>
      <HoverInfo content={t("composer.addMenu.title")}>
        <Button
          type="button"
          data-composer-tools-trigger
          aria-expanded={open}
          aria-controls={open ? panelId : undefined}
          aria-haspopup="dialog"
          aria-label={t("composer.addMenu.title")}
          onClick={onClick}
          variant="ghost"
          size="icon"
          className="size-8 shrink-0 rounded-xl p-0 text-text-secondary shadow-none hover:bg-hover-bg hover:text-text-base aria-expanded:bg-hover-bg aria-expanded:text-text-base"
        >
          <Icon {...composerActionIconProps} aria-hidden="true" />
        </Button>
      </HoverInfo>
    </MenuTriggerOpenContext.Provider>
  );
}
