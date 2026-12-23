import { HoverInfo } from "./ui/HoverInfo";
import { MenuTriggerOpenContext } from "./ui/MorphPanelLayoutContext";
import { Plus, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";

// Plus and ArrowUp occupy only 14 of Lucide's 24 units. Match the visible
// extent of the adjacent 16px ring and model mark without widening the button.
export const composerActionIconProps = { size: 16, viewBox: "4 4 16 16", strokeWidth: 1.25 } as const;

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
