import { HoverInfo } from "../ui/HoverInfo";
// MarketSkillCard — a single tile in the Skills Market grid.
//
// Renders a skill discovered via the SkillsMP REST API: name, author,
// description, ⭐ stars, last-updated date, plus an install / installed
// affordance. Click `+` flows up via `onInstall` so the parent can run the
// scan → AI review → install pipeline.

import { FontAwesomeIcon } from "@fortawesome/react-fontawesome";
import { useTranslation } from "react-i18next";
import type { MarketSkill } from "../../types";
import { Button } from "../shadcn/button";

export interface MarketSkillCardProps {
  skill: MarketSkill;
  installed: boolean;
  onPrepareInstall: () => void;
  onInstall: (skill: MarketSkill) => void;
}

function formatStars(n: number): string {
  if (n >= 1000) return `${(n / 1000).toFixed(1)}k`;
  return n.toString();
}

function formatUpdated(epochSeconds: number): string {
  const ms = epochSeconds * 1000;
  const date = new Date(ms);
  // Locale-aware ymd. Falls back to ISO if the locale renders empty.
  try {
    return new Intl.DateTimeFormat(undefined, {
      year: "numeric",
      month: "short",
      day: "numeric",
    }).format(date);
  } catch {
    return date.toISOString().slice(0, 10);
  }
}

export function MarketSkillCard({ skill, installed, onPrepareInstall, onInstall }: MarketSkillCardProps) {
  const { t } = useTranslation();
  return (
    <HoverInfo content={skill.skillUrl}><div
      data-app-surface="card"
      className="flex flex-col min-w-0 h-full rounded-xl border border-border-theme bg-elevated-bg p-4 hover:border-text-secondary transition-colors"

    >
      {/* Header: name + author */}
      <div className="flex items-start justify-between gap-2 mb-2">
        <div className="min-w-0 flex-1">
          <div className="text-[14px] font-medium text-text-base truncate">
            {skill.name}
          </div>
          <div className="text-[11px] text-text-secondary truncate mt-0.5">
            <FontAwesomeIcon icon={["fab", "github"]} className="mr-1 text-[10px]" />
            {skill.author}
          </div>
        </div>
        {installed ? (
          <HoverInfo content={t("skillsView.market_already_installed")}><span
            className="text-[11px] bg-green-50 border border-green-200 text-green-700 rounded-full px-2 py-0.5 flex-shrink-0 whitespace-nowrap"

          >
            <FontAwesomeIcon icon={["fas", "check"]} className="mr-1" />
            {t("skillsView.market_already_installed")}
          </span></HoverInfo>
        ) : (
          <HoverInfo content={t("skillsView.market_install_button")}><Button variant="ghost" size="icon"
            onPointerEnter={onPrepareInstall}
            onFocus={onPrepareInstall}
            onClick={() => onInstall(skill)}
            className="w-7 h-7 rounded-full border border-border-theme text-text-secondary hover:text-text-base"
            aria-label={t("skillsView.market_install_button")}
          >
            <FontAwesomeIcon icon={["fas", "plus"]} className="text-xs" />
          </Button></HoverInfo>
        )}
      </div>

      {/* Description */}
      <p className="text-[12px] text-text-secondary line-clamp-3 leading-relaxed mb-3 flex-1">
        {skill.description}
      </p>

      {/* Footer: stars + updated */}
      <div className="flex items-center justify-between gap-2 flex-wrap text-[11px] text-text-secondary mt-auto pt-2 border-t border-border-theme">
        <HoverInfo content={`${skill.stars} stars`}><span className="flex items-center gap-1" >
          <FontAwesomeIcon icon={["fas", "star"]} className="text-yellow-500" />
          {formatStars(skill.stars)}
        </span></HoverInfo>
        <HoverInfo content={`Updated ${formatUpdated(skill.updatedAt)}`}><span >
          {formatUpdated(skill.updatedAt)}
        </span></HoverInfo>
      </div>
    </div></HoverInfo>
  );
}
