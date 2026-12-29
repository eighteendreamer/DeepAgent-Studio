import { FolderTree, Globe, KeyRound, LogOut, Play, Terminal } from "lucide-react";
import { HoverInfo } from "../ui/HoverInfo";
// SkillRiskBadge — small chip displaying a single static-scan finding's
// category and severity (consumed by SkillInstallDialog's risk list).
//
// Severity drives color: safe = gray, warning = amber, danger = red.
// Category drives the leading icon. The full detail message (file/line/text)
// is exposed via the `title` attribute so the chip stays compact.

import { useTranslation } from "react-i18next";
import type { RiskCategory, RiskSeverity } from "../../types";

const CATEGORY_ICONS: Record<RiskCategory, typeof Terminal> = {
  shell: Terminal,
  execution: Play,
  network: Globe,
  credential: KeyRound,
  filesystem: FolderTree,
  exfiltration: LogOut,
};

const SEVERITY_STYLES: Record<RiskSeverity, string> = {
  safe: "bg-gray-50 text-gray-600 border-gray-200",
  warning: "bg-amber-50 text-amber-700 border-amber-200",
  danger: "bg-red-50 text-red-700 border-red-200",
};

export interface SkillRiskBadgeProps {
  category: RiskCategory;
  severity: RiskSeverity;
  detail?: string;
  className?: string;
}

export function SkillRiskBadge({
  category,
  severity,
  detail,
  className = "",
}: SkillRiskBadgeProps) {
  const { t } = useTranslation();
  const Icon = CATEGORY_ICONS[category];
  const style = SEVERITY_STYLES[severity];
  return (
    <HoverInfo content={detail ?? `${category} (${severity})`}><span
      className={`inline-flex items-center gap-1 text-[11px] rounded-full px-2 py-0.5 border whitespace-nowrap ${style} ${className}`}

    >
      <Icon className="size-3 shrink-0" />
      <span>{t(`skillRisk.category.${category}`)}</span>
      <span className="opacity-60">·</span>
      <span>{t(`skillRisk.severity.${severity}`)}</span>
    </span></HoverInfo>
  );
}
