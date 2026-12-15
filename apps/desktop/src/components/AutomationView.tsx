import {
  Bell,
  CalendarCheck2,
  ChartNoAxesCombined,
  ChevronDown,
  Clock3,
  LayoutTemplate,
  MessageSquarePlus,
  Trash2,
  type LucideIcon,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { useListBatch } from "./ui/ListBatch";
import { useTranslation } from "react-i18next";
import {
  createAutomationViaChat,
  createScheduledTask,
  deleteScheduledTask,
  listScheduledTasks,
  type ScheduledTask,
} from "../api";
import { message } from "./message";
import { Button } from "./shadcn/button";
import { Checkbox } from "./shadcn/checkbox";
import {
  Dialog,
  DialogContent,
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
import { Input } from "./shadcn/input";
import { Textarea } from "./shadcn/textarea";

const TEMPLATES = [
  { id: "dailyBriefing", cron: "0 9 * * *", icon: Bell },
  { id: "weeklyReview", cron: "0 9 * * 1", icon: CalendarCheck2 },
  { id: "projectMonitoring", cron: "0 18 * * 1-5", icon: ChartNoAxesCombined },
] as const;

type TemplateId = (typeof TEMPLATES)[number]["id"];

function failureText(error: unknown, desktopRequired: string): string {
  const text = error instanceof Error ? error.message : String(error);
  return text.includes("desktop-required") ? desktopRequired : text;
}

export function AutomationView() {
  const { t, i18n } = useTranslation();
  const [tasks, setTasks] = useState<ScheduledTask[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [pendingDelete, setPendingDelete] = useState<string | null>(null);
  const [templatesOpen, setTemplatesOpen] = useState(false);
  const [helpOpen, setHelpOpen] = useState(false);
  const [customOpen, setCustomOpen] = useState(false);

  const { rows, more } = useListBatch(tasks ?? []);
  const refresh = useCallback(async () => {
    try {
      setTasks(await listScheduledTasks());
      setLoadError(null);
    } catch (error) {
      setTasks([]);
      setLoadError(failureText(error, t("automationView.desktopRequired")));
    }
  }, [t]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  async function create(cron: string, prompt: string, recurring: boolean, busy: string) {
    setBusyId(busy);
    try {
      await createScheduledTask(cron, prompt, recurring);
      message.success(t("automationView.created"));
      setCustomOpen(false);
      setTemplatesOpen(false);
      await refresh();
    } catch (error) {
      message.error(failureText(error, t("automationView.desktopRequired")));
    } finally {
      setBusyId(null);
    }
  }

  async function remove(id: string) {
    setBusyId(id);
    try {
      await deleteScheduledTask(id);
      setPendingDelete(null);
      message.success(t("automationView.deleted"));
      await refresh();
    } catch (error) {
      message.error(failureText(error, t("automationView.desktopRequired")));
    } finally {
      setBusyId(null);
    }
  }

  function createTemplate(id: TemplateId) {
    const template = TEMPLATES.find((item) => item.id === id);
    if (!template) return;
    void create(template.cron, t(`automationView.prompts.${id}`), true, id);
  }

  return (
    <div data-app-surface="workspace" className="relative flex h-full w-full flex-col overflow-hidden bg-white">
      <div className="absolute right-8 top-6 z-10 flex items-center gap-3">
        <Button
          variant="ghost"
          className="h-auto rounded-lg bg-black/5 px-4 py-1.5 text-[13px] font-medium text-text-base hover:bg-black/10"
          onClick={() => setTemplatesOpen(true)}
        >
          <LayoutTemplate className="h-3.5 w-3.5" aria-hidden="true" />
          {t("automationView.viewTemplates")}
        </Button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button className="h-auto rounded-lg bg-text-base px-4 py-1.5 text-[13px] font-medium text-white hover:bg-black">
              <MessageSquarePlus className="h-3.5 w-3.5" aria-hidden="true" />
              {t("automationView.createViaChat")}
              <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={() => createAutomationViaChat(t("automationView.chatPrompt"))}>
              {t("automationView.createViaChat")}
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => setCustomOpen(true)}>
              {t("automationView.custom")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>

      <div className="flex flex-1 flex-col items-center overflow-y-auto px-12 pb-16 pt-[10vh]">
        <div className="mb-16 text-center">
          <h1 data-app-surface="caption" className="mb-2 text-3xl font-semibold text-text-base">{t("automationView.title")}</h1>
          <p data-app-surface="caption" className="text-[13px] text-text-secondary">
            {t("automationView.subtitle")}
            <button type="button" className="text-blue-500 hover:underline" onClick={() => setHelpOpen(true)}>
              {t("automationView.learnMore")}
            </button>
          </p>
        </div>

        {loadError && (
          <div data-app-surface="card" className="mb-8 flex items-center gap-3 rounded-xl px-4 py-3 text-[13px] text-text-base">
            <span>{loadError}</span>
            <Button variant="ghost" className="h-auto px-2 py-1 text-[13px]" onClick={() => void refresh()}>
              {t("automationView.retry")}
            </Button>
          </div>
        )}

        {tasks && tasks.length > 0 ? (
          <ul className="flex w-full max-w-2xl flex-col gap-3">
            {rows.map((task) => (
              <li key={task.id} data-app-surface="card" className="rounded-2xl px-4 py-3">
                <div className="flex items-start justify-between gap-4">
                  <div className="min-w-0">
                    <p className="line-clamp-2 text-[13px] text-text-base">{task.prompt}</p>
                    <p className="mt-1 text-[12px] text-text-secondary">
                      <span className="font-mono">{task.cron}</span>
                      {" · "}
                      {task.recurring ? t("automationView.recurring") : t("automationView.once")}
                      {" · "}
                      {task.nextRunAt == null
                        ? t("automationView.noNextRun")
                        : t("automationView.nextRun", {
                          time: new Date(task.nextRunAt).toLocaleString(i18n.language, {
                            month: "short", day: "numeric", hour: "2-digit", minute: "2-digit",
                          }),
                        })}
                    </p>
                  </div>
                  <Button
                    variant="ghost"
                    className="h-auto shrink-0 px-2 py-1 text-[12px] text-text-secondary"
                    disabled={busyId === task.id}
                    onClick={() => {
                      if (pendingDelete === task.id) void remove(task.id);
                      else setPendingDelete(task.id);
                    }}
                  >
                    <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                    {pendingDelete === task.id ? t("automationView.confirmDelete") : t("automationView.delete")}
                  </Button>
                </div>
              </li>
            ))}
            {more && <li>{more}</li>}
          </ul>
        ) : tasks && !loadError ? (
          <EmptyState busyId={busyId} onCreate={createTemplate} />
        ) : null}
      </div>

      {templatesOpen && <TemplateDialog
        open={templatesOpen}
        busyId={busyId}
        onClose={() => setTemplatesOpen(false)}
        onCreate={createTemplate}
      />}
      {customOpen && <CustomDialog
        open={customOpen}
        saving={busyId === "custom"}
        onClose={() => { if (busyId !== "custom") setCustomOpen(false); }}
        onCreate={(cron, prompt, recurring) => void create(cron, prompt, recurring, "custom")}
      />}
      <Dialog open={helpOpen} onOpenChange={setHelpOpen}>
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle>{t("automationView.helpTitle")}</DialogTitle>
          </DialogHeader>
          <p className="px-6 pb-6 text-[13px] leading-6 text-text-secondary">{t("automationView.helpBody")}</p>
        </DialogContent>
      </Dialog>
    </div>
  );
}

function EmptyState({ busyId, onCreate }: { busyId: string | null; onCreate: (id: TemplateId) => void }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col items-center">
      <div className="mb-8 flex h-20 w-20 items-center justify-center rounded-full border-[3px] border-text-base">
        <Clock3 className="h-10 w-10 text-text-base" aria-hidden="true" />
      </div>
      <h2 data-app-surface="caption" className="mb-6 text-base font-medium text-text-base">{t("automationView.createFirst")}</h2>
      <div className="flex items-center gap-3">
        {TEMPLATES.map((template) => (
          <TemplateButton key={template.id} icon={template.icon} label={t(`automationView.${template.id}`)}
            disabled={busyId != null} onClick={() => onCreate(template.id)} />
        ))}
      </div>
    </div>
  );
}

function TemplateButton({ icon: Icon, label, disabled, onClick }: {
  icon: LucideIcon; label: string; disabled: boolean; onClick: () => void;
}) {
  return (
    <Button
      variant="ghost"
      disabled={disabled}
      onClick={onClick}
      className="h-auto rounded-lg bg-black/5 px-4 py-2 text-[13px] text-text-secondary shadow-sm hover:bg-black/10 hover:text-text-base"
    >
      <Icon className="h-3.5 w-3.5" aria-hidden="true" />
      {label}
    </Button>
  );
}

function TemplateDialog({ open, busyId, onClose, onCreate }: {
  open: boolean; busyId: string | null; onClose: () => void; onCreate: (id: TemplateId) => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onClose(); }}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>{t("automationView.viewTemplates")}</DialogTitle>
        </DialogHeader>
        <ul className="space-y-2 px-6 pb-6">
          {TEMPLATES.map((template) => (
            <li key={template.id} className="flex items-center justify-between gap-4 rounded-xl border border-border-theme px-3 py-3">
              <div>
                <p className="text-[13px] font-medium text-text-base">{t(`automationView.${template.id}`)}</p>
                <p className="text-[12px] text-text-secondary">{t(`automationView.schedule.${template.id}`)}</p>
              </div>
              <Button className="rounded-full" disabled={busyId != null} onClick={() => onCreate(template.id)}>
                {busyId === template.id ? t("automationView.saving") : t("automationView.save")}
              </Button>
            </li>
          ))}
          <p className="pt-1 text-[12px] text-text-secondary">{t("automationView.expires")}</p>
        </ul>
      </DialogContent>
    </Dialog>
  );
}

function CustomDialog({ open, saving, onClose, onCreate }: {
  open: boolean;
  saving: boolean;
  onClose: () => void;
  onCreate: (cron: string, prompt: string, recurring: boolean) => void;
}) {
  const { t } = useTranslation();
  const [prompt, setPrompt] = useState("");
  const [cron, setCron] = useState("0 9 * * 1-5");
  const [recurring, setRecurring] = useState(true);

  useEffect(() => {
    if (!open) return;
    setPrompt("");
    setCron("0 9 * * 1-5");
    setRecurring(true);
  }, [open]);

  const ready = prompt.trim().length > 0 && cron.trim().length > 0 && !saving;

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next && !saving) onClose(); }}>
      <DialogContent className="max-w-lg" closeOnBackdrop={!saving} closeOnEscape={!saving}>
        <DialogHeader>
          <DialogTitle>{t("automationView.customTitle")}</DialogTitle>
        </DialogHeader>
        <form
          className="space-y-4 px-6 pb-6"
          onSubmit={(event) => {
            event.preventDefault();
            if (!ready) return;
            onCreate(cron.trim(), prompt.trim(), recurring);
          }}
        >
          <label className="block text-[12px] font-medium text-text-base">
            {t("automationView.promptLabel")}
            <Textarea
              value={prompt}
              maxLength={4000}
              onChange={(event) => setPrompt(event.target.value)}
              placeholder={t("automationView.promptPlaceholder")}
              className="mt-1.5"
            />
          </label>
          <label className="block text-[12px] font-medium text-text-base">
            {t("automationView.cronLabel")}
            <Input
              value={cron}
              onChange={(event) => setCron(event.target.value)}
              placeholder="0 9 * * 1-5"
              className="mt-1.5 font-mono"
            />
            <span className="mt-1 block font-normal text-text-secondary">{t("automationView.cronHint")}</span>
          </label>
          <label className="flex items-center gap-2 text-[13px] text-text-base">
            <Checkbox checked={recurring} onCheckedChange={(value) => setRecurring(value === true)} />
            {t("automationView.recurringLabel")}
          </label>
          <p className="text-[12px] text-text-secondary">{t("automationView.expires")}</p>
          <DialogFooter className="p-0">
            <Button type="button" variant="ghost" disabled={saving} onClick={onClose}>{t("automationView.cancel")}</Button>
            <Button type="submit" className="rounded-full" disabled={!ready}>
              {saving ? t("automationView.saving") : t("automationView.save")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
