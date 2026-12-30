import type { KeyboardEventHandler, ReactNode } from "react";
import { Search, X } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "../../shadcn/button";
import { Input } from "../../shadcn/input";
import { GlobalModal } from "../../ui/GlobalModal";

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
  query: string;
  onQueryChange: (query: string) => void;
  onKeyDown?: KeyboardEventHandler<HTMLInputElement>;
  placeholder: string;
  children: ReactNode;
  footer?: ReactNode;
}

/** Local integration of the Arc command-palette pattern used for session search. */
export function CommandPalette({
  open,
  onClose,
  query,
  onQueryChange,
  onKeyDown,
  placeholder,
  children,
  footer,
}: CommandPaletteProps) {
  const { t } = useTranslation();
  return (
    <GlobalModal
      open={open}
      onClose={onClose}
      zIndexClass="z-[100]"
      backdropClassName="!bg-black/10"
      panelClassName="h-[min(620px,calc(100vh-96px))] w-[min(640px,calc(100vw-32px))] max-h-[calc(100vh-48px)] overflow-hidden rounded-2xl border border-border-theme bg-elevated-bg shadow-2xl"
    >
      <div className="flex items-center gap-3 border-b border-border-theme px-4 py-3">
        <Search className="size-4 shrink-0 text-text-secondary" aria-hidden="true" />
        <Input
          type="search"
          autoFocus
          value={query}
          onKeyDown={onKeyDown}
          onChange={(event) => onQueryChange(event.target.value)}
          placeholder={placeholder}
          aria-label={placeholder}
          className="h-8 flex-1 rounded-lg border-0 bg-transparent px-0 text-sm shadow-none focus-visible:ring-0"
        />
        <Button variant="ghost" size="icon" className="size-7 rounded-lg" onClick={onClose} aria-label={t("arc.commandPalette.closeSearch")}>
          <X className="size-4" aria-hidden="true" />
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-2 py-2">{children}</div>
      {footer && <div className="border-t border-border-theme px-4 py-2">{footer}</div>}
    </GlobalModal>
  );
}
