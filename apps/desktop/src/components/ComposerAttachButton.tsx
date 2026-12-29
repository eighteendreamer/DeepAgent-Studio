import { HoverInfo } from "./ui/HoverInfo";
import { MenuTriggerOpenContext } from "./ui/MorphPanelLayoutContext";
import { Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";

export const composerActionIconProps = { size: 16, strokeWidth: 1.8 } as const;

type Props = {
  open: boolean;
  disabled?: boolean;
  panelId: string;
  onClick: () => void;
};

export function ComposerAttachButton({ open, panelId, onClick, disabled }: Props) {
  const { t } = useTranslation();

  return (
    <MenuTriggerOpenContext.Provider value={open}>
      <HoverInfo content={t("composer.addMenu.title")}>
        <Button
          type="button"
          data-composer-tools-trigger
          disabled={disabled}
          aria-expanded={open}
          aria-controls={open ? panelId : undefined}
          aria-haspopup="dialog"
          aria-label={t("composer.addMenu.title")}
          onClick={onClick}
          variant="ghost"
          size="icon"
          className="shadow-none aria-expanded:text-text-base"
        >
          <Plus {...composerActionIconProps} aria-hidden="true" />
        </Button>
      </HoverInfo>
    </MenuTriggerOpenContext.Provider>
  );
}
