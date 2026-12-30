import { ChevronDown, ShieldCheck, SquareTerminal, Terminal } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { ApprovalRequest } from "../types";
import { Button } from "./shadcn/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./shadcn/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "./shadcn/dropdown-menu";
import { Panel } from "./ui/Panel";

interface Props {
  request: ApprovalRequest | null;
  presentation?: "inline" | "modal";
  /** How many approvals are queued in total (including the current one). */
  queueCount?: number;
  disabled?: boolean;
  /** `scope` widens the answer; omit it to approve this call only. */
  onApprove: (req: ApprovalRequest, scope?: string) => void;
  onReject: (req: ApprovalRequest) => void;
}

function riskClasses(risk: string): string {
  switch (risk.toLowerCase()) {
    case "high":
      return "bg-red-100 text-red-700";
    case "medium":
      return "bg-amber-100 text-amber-700";
    case "ask":
      return "bg-blue-100 text-blue-700";
    default:
      return "bg-gray-100 text-gray-600";
  }
}

function formatArgumentValue(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  if (Array.isArray(value)) return value.map(formatArgumentValue).filter(Boolean).join(", ");
  if (typeof value === "object") {
    return Object.entries(value as Record<string, unknown>)
      .map(([key, nested]) => `${key}: ${formatArgumentValue(nested)}`)
      .join("\n");
  }
  return String(value);
}

function approvalContent(argumentsText: string): string[] {
  const raw = argumentsText.trim();
  if (!raw) return [];

  try {
    const parsed = JSON.parse(raw) as unknown;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      const obj = parsed as Record<string, unknown>;
      if (typeof obj.command === "string") return [obj.command];
      if (typeof obj.path === "string") return [obj.path];

      const entries = Object.entries(obj)
        .map(([key, value]) => {
          const formatted = formatArgumentValue(value);
          return formatted ? `${key}: ${formatted}` : "";
        })
        .filter(Boolean);
      if (entries.length > 0) return entries;
    }

    const formatted = formatArgumentValue(parsed);
    return formatted ? [formatted] : [];
  } catch {
    return [raw];
  }
}

function computerAuthorizationSummary(request: ApprovalRequest, t: (key: string, options?: Record<string, unknown>) => string): string[] {
  try {
    const args = JSON.parse(request.arguments) as Record<string, unknown>;
    const summary: string[] = [];
    if (args.all_applications === true) {
      summary.push(t("approvalDialog.authorizationAllApps"), t("approvalDialog.authorizationUntilRevoked"));
    } else if (Array.isArray(args.origins)) {
      summary.push(t("approvalDialog.authorizationBrowser"));
      summary.push(t("approvalDialog.authorizationExpires", { duration: typeof args.expires_at === "number" ? t("approvalDialog.eightHours") : t("approvalDialog.asAuthorized") }));
      summary.push(...args.origins.filter((origin): origin is string => typeof origin === "string"));
    } else if (typeof args.executable === "string") {
      summary.push(t("approvalDialog.authorizationApp"), args.executable);
      summary.push(t("approvalDialog.authorizationUntilRevoked"));
    }
    if (args.foreground === true) {
      summary.push(t("approvalDialog.foregroundPermission"), t("approvalDialog.foregroundWarning"), args.provider === "macos-ax" || args.provider === "linux-x11-atspi" ? t("approvalDialog.stopFromSettings") : t("approvalDialog.emergencyStop"));
    } else if (typeof args.control === "boolean") {
      summary.push(t(args.control ? "approvalDialog.observeAndInput" : "approvalDialog.observeOnly"));
    }
    return summary;
  } catch {
    return [];
  }
}

/**
 * Tool approvals can appear beside the composer or as a blocking modal for
 * settings actions that need an explicit decision.
 */
export function ApprovalDialog({
  request,
  presentation = "inline",
  queueCount = 0,
  disabled = false,
  onApprove,
  onReject,
}: Props) {
  const { t } = useTranslation();
  const remaining = Math.max(0, queueCount - 1);
  const content = request ? approvalContent(request.arguments) : [];

  if (!request) return null;

  const allowPrefix = request.scopes?.includes("command_prefix") && !!request.command_prefix;
  const allowSession = request.scopes?.includes("tool_session");
  const hasScopes = allowPrefix || allowSession;
  const isTerminal = request.tool === "bash";
  const isComputerAuthorization = request.tool === "computer_control_authorize";
  const risk = request.risk.toLowerCase();
  const riskLabel = ["high", "medium", "low", "ask"].includes(risk)
    ? t(`approvalDialog.levels.${risk}`)
    : t("approvalDialog.risk", { risk: request.risk });
  const ToolIcon = isTerminal ? SquareTerminal : ShieldCheck;

  if (presentation === "modal") {
    const summary = isComputerAuthorization ? computerAuthorizationSummary(request, t) : content;
    return (
      <Dialog open onOpenChange={() => {}}>
        <DialogContent
          className="max-w-xl"
          closeOnBackdrop={false}
          closeOnEscape={false}
          aria-labelledby="approval-modal-title"
          aria-describedby="approval-modal-description"
        >
          <DialogHeader className="flex-col items-stretch justify-start gap-2">
            <div className="mb-2 flex items-center gap-2 text-text-secondary">
              <ToolIcon size={16} aria-hidden="true" />
              <span className="font-mono text-[12px]">{request.tool}</span>
              <span className={`rounded-full px-2.5 py-1 text-xs font-medium ${riskClasses(request.risk)}`}>
                {riskLabel}
              </span>
            </div>
            <DialogTitle id="approval-modal-title">
              {isComputerAuthorization ? t("approvalDialog.confirmComputerAuthorization") : `${t("approvalDialog.requestTool")}${request.tool}`}
            </DialogTitle>
            <DialogDescription id="approval-modal-description">
              {isComputerAuthorization
                ? t("approvalDialog.computerAuthorizationDescription")
                : request.reason || `${t("approvalDialog.requestTool")}${request.tool}`}
            </DialogDescription>
          </DialogHeader>
          {summary.length > 0 && (
            <div className="mx-6 mb-5 max-h-56 space-y-2 overflow-y-auto rounded-lg border border-border-theme bg-hover-bg px-4 py-3 text-[13px] text-text-base">
              {summary.map((line, index) => <p key={`${index}:${line}`} className="break-all">{line}</p>)}
            </div>
          )}
          <DialogFooter>
            <Button disabled={disabled} variant="outline" onClick={() => onReject(request)}>
              {t("approvalDialog.reject")}
            </Button>
            <Button disabled={disabled} onClick={() => onApprove(request)}>
              {isComputerAuthorization ? t("approvalDialog.confirmAuthorization") : t("approvalDialog.approve")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    );
  }

  return (
    <Panel
      menu={false}
      role="region"
      aria-label={`${t("approvalDialog.requestTool")}${request.tool}`}
      className="approval-card flex min-h-0 w-full max-w-[882px] flex-col overflow-hidden rounded-[20px] border border-border-theme bg-elevated-bg shadow-sm"
      style={{ maxHeight: "inherit" }}
    >
      <div className="flex shrink-0 flex-wrap items-center gap-x-2.5 gap-y-1 px-5 pt-5 text-text-secondary">
        <ToolIcon size={18} className="shrink-0" aria-hidden="true" />
        <span className={`min-w-0 flex-1 break-all text-base font-bold leading-6 text-text-base ${isTerminal ? "" : "font-mono"}`}>
          {isTerminal ? t("approvalDialog.confirmCommand") : request.tool}
        </span>
        <span
          className={`rounded-full px-2.5 py-1 text-xs font-medium ${riskClasses(request.risk)}`}
        >
          {riskLabel}
        </span>
        {remaining > 0 && (
          <span className="ml-auto text-[11px]">
            {t("approvalDialog.pending", { count: remaining })}
          </span>
        )}
      </div>

      <div className="min-h-0 overflow-y-auto overscroll-contain px-5 pt-4 pb-2">
        <p className="text-sm leading-5 text-text-base [overflow-wrap:anywhere]">
          {request.reason || `${t("approvalDialog.requestTool")}${request.tool}`}
        </p>
        {content.length > 0 && (
          <div className="mt-4 flex items-start gap-2 rounded-xl bg-ui-tint px-3.5 py-[13px] text-text-base">
            {isTerminal && <Terminal className="mt-0.5 size-4 shrink-0 text-text-secondary" aria-hidden="true" />}
            <pre className="min-w-0 whitespace-pre-wrap font-mono text-sm font-medium leading-5 [overflow-wrap:anywhere]">{content.join("\n")}</pre>
          </div>
        )}
      </div>

      <div className="flex shrink-0 flex-wrap items-center justify-end gap-2.5 px-5 pt-2 pb-5">
        <Button
          disabled={disabled}
          variant="outline"
          className="font-normal shadow-none"
          onClick={() => onReject(request)}
        >
          {t("approvalDialog.reject")}
        </Button>
        <div className="flex shrink-0 items-center">
          <Button
            disabled={disabled}
            className={`shadow-none ${hasScopes ? "rounded-r-none" : ""}`}
            onClick={() => onApprove(request)}
          >
            {t("approvalDialog.approve")}
          </Button>
          {hasScopes && (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button
                  disabled={disabled}
                  className="relative size-9 rounded-l-none p-0 shadow-none before:absolute before:left-0 before:h-4 before:w-px before:bg-white/40"
                  aria-label={t("approvalDialog.moreScopes")}
                >
                  <ChevronDown size={16} aria-hidden="true" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent
                reveal="menu"
                side="top"
                align="end"
                collisionPadding={16}
                className="max-w-[min(360px,calc(100vw-32px))]"
              >
                {/* Drawn only from scopes the backend gate actually honors. */}
                {allowPrefix && (
                  <DropdownMenuItem
                    disabled={disabled}
                    className="whitespace-normal [overflow-wrap:anywhere]"
                    onSelect={() => onApprove(request, "command_prefix")}
                  >
                    {t("approvalDialog.approvePrefix", { prefix: request.command_prefix })}
                  </DropdownMenuItem>
                )}
                {allowSession && (
                  <DropdownMenuItem disabled={disabled} onSelect={() => onApprove(request, "tool_session")}>
                    {t("approvalDialog.approveSession")}
                  </DropdownMenuItem>
                )}
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </div>
      </div>
    </Panel>
  );
}
