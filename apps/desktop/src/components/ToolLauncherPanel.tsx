import { explicitLabel, toolDescription, toolLabel } from "./plugins/toolLabels";
import { useTranslation } from "react-i18next";
import { useKeyboardBindings } from "../keyboardShortcuts";
import { toolIconComponent } from "./plugins/toolIconComponents";

export interface ToolLauncherCard {
  id?: string;
  title: string;
  desc: string;
  type: string;
}

interface Props<T extends ToolLauncherCard = ToolLauncherCard> {
  cards: T[];
  onSelect: (card: T) => void;
  showHeading?: boolean;
  variant?: "sidebar" | "bottom" | "codex";
}

export function ToolLauncherPanel<T extends ToolLauncherCard>({
  cards,
  onSelect,
  variant = "sidebar",
  showHeading = false,
}: Props<T>) {
  const { t } = useTranslation();
  const { toolLabel: shortcutFor } = useKeyboardBindings();
  const bottom = variant === "bottom";
  const codexLauncher = variant === "codex";
  return (
    <div data-app-surface="workspace" data-tool-launcher={variant}
      className={`min-h-0 w-full flex-1 overflow-y-auto bg-bg-base px-4 pb-3 ${codexLauncher ? "grid place-items-center" : ""}`}>
      {showHeading && (
        <h2 className="flex h-[50px] items-center pr-20 text-sm font-semibold text-text-base">
          {t("chatView.openTools", { defaultValue: "Open tools" })}
        </h2>
      )}
      <div className={`${bottom
        ? "mx-auto grid w-full max-w-[1056px] grid-cols-[repeat(auto-fit,minmax(min(100%,238px),1fr))] gap-x-4 gap-y-1 pt-3"
        : "grid gap-1 pt-1"} ${codexLauncher ? "max-h-full w-full overflow-y-auto" : ""}`}>
        {cards.map(card => {
          const Icon = toolIconComponent(card.type, "launcher");
          const title = explicitLabel(card.title, card.type)
            || t(`chatView.tools.${card.type}`, { defaultValue: toolLabel(card.type) });
          const shortcut = shortcutFor(card.type);
          const description = variant === "sidebar" && (explicitLabel(card.desc, card.type, "Desc")
            || t(`chatView.tools.${card.type}Desc`, { defaultValue: toolDescription(card.type) }));

          return (
            <button
              key={card.id ?? `${card.type}:${card.title}`}
              data-tool={card.type}
              type="button"
              onClick={() => onSelect(card)}
              className="flex min-h-11 min-w-0 flex-wrap items-center gap-x-2.5 gap-y-1 rounded-xl px-3 py-2 text-left text-sm font-medium text-text-base transition-colors duration-100 ease-out hover:bg-ui-tint focus-visible:bg-ui-tint focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--theme-accent)] active:bg-hover-bg motion-reduce:transition-none"
            >
              <Icon className="size-4 shrink-0 text-text-secondary" strokeWidth={1.8} aria-hidden="true" />
              <span className="min-w-0 flex-1 basis-[4em] [overflow-wrap:anywhere]">
                {title}
                {description && <span className="mt-0.5 block text-xs font-normal text-text-secondary">{description}</span>}
              </span>
              {shortcut && (
                <span className="ml-auto max-w-full rounded-md bg-ui-tint px-[7px] py-[3px] text-xs font-normal leading-4 text-text-secondary [overflow-wrap:anywhere]">
                  {shortcut.replace(/\+/g, " + ")}
                </span>
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}
