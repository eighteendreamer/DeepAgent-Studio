import type { ScheduledTask } from "../../api";

export const periods = [
  ["daily", "* * *"], ["weekdays", "* * 1-5"],
  ...["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].map((day, i) => [day, "* * " + (i + 1) % 7]),
  ["monthly", "1 * *"],
];
export type Task = ScheduledTask & {
  summary?: boolean;
  preview: boolean;
  title: string;
  paused?: boolean;
  draft: string;
};

export const projectLabel = (path?: string | null) => path?.split(/[\\/]/).filter(Boolean).pop() || path || "";
export const effortLabel = (value?: string, translate?: (key: string) => string) => {
  const key = value || "default";
  return translate ? translate(`automationView.editor.effortValues.${key}`) : key;
};

export function fromSchedule(schedule: ScheduledTask, preview = false): Task {
  return { ...schedule, preview, title: schedule.title || schedule.prompt.trim().split("\n")[0].slice(0, 48),
    draft: "" };
}

export function describe(task: Pick<Task, "cron" | "recurring">) {
  const [minute, hour, ...rest] = task.cron.trim().split(/\s+/);
  const period = periods.find(([, rule]) => rule === rest.join(" "))?.[0];
  const simple = period && /^\d+$/.test(hour) && /^\d+$/.test(minute) && +hour < 24 && +minute < 60;
  const time = simple ? hour.padStart(2,"0") + ":" + minute.padStart(2,"0") : "";
  const frequency = !task.recurring ? "once" : simple ? period : "custom";
  return { time, frequency, schedule: simple && task.recurring ? frequency + " " + time : task.cron + (task.recurring ? "" : " · once") };
}

export function receiptState(task: Task) {
  if (task.preview) return "preview";
  if (task.archived) return "archived";
  if (task.exhausted) return "exhausted";
  if (task.paused) return "paused";
  if (!task.nextRunAt) return "saved";
  if (!task.recurring) return "once";
  return describe(task).time ? "active" : "custom";
}

// Only estimate the editor's fixed local-time presets. Live deadlines come from the scheduler.
export function previewDeadline(cron: string, now = new Date()) {
  const { time, frequency } = describe({ cron, recurring: true });
  if (!time) return null;
  const [hour, minute] = time.split(":").map(Number);
  const weekday = periods.find(([name]) => name === frequency)?.[1].split(" ")[2];
  const candidate = new Date(now);
  candidate.setHours(hour, minute, 0, 0);
  for (let i = 0; i <= 31; i++, candidate.setDate(candidate.getDate() + 1)) {
    if (candidate <= now) continue;
    const day = candidate.getDay();
    if (frequency === "daily" || (frequency === "weekdays" && day > 0 && day < 6)
      || (frequency === "monthly" && candidate.getDate() === 1) || weekday === String(day)) return +candidate;
  }
  return null;
}

export function runLabel(task: Pick<Task,"lastRun">, translate?: (key: string) => string) {
  const run = task.lastRun;
  if (!run) return "";
  if (!run.finished) return translate ? translate("automationView.runtime.running") : "running";
  const key = ({succeeded:"completed",completed:"completed",cancelled:"cancelled",canceled:"cancelled",failed:"failed",interrupted:"interrupted"} as Record<string,string>)[run.state.toLowerCase()] || "unknown";
  return translate ? translate(`automationView.runtime.${key}`) : key;
}

export function subtitle(task: Task, translate?: (key: string) => string, locale?: string) {
  const text = (key: string) => translate ? translate(key) : key;
  if (task.archived) return text("automationView.runtime.archived");
  if (task.exhausted) return text("automationView.runtime.exhausted");
  const { frequency } = describe(task);
  const frequencyLabel = text(`automationView.frequency.${frequency}`);
  if (task.paused) return text("automationView.runtime.pausedWithFrequency").replace("{{frequency}}", frequencyLabel);
  if (!task.nextRunAt) return task.recurring && frequency !== "custom" && describe(task).time
    ? `${frequencyLabel} ${describe(task).time}`
    : `${task.cron}${task.recurring ? "" : " · " + text("automationView.once")}`;
  const date = new Date(task.nextRunAt);
  const today = new Date(), tomorrow = new Date();
  tomorrow.setDate(today.getDate() + 1);
  const prefix = date.toDateString() === today.toDateString() ? text("automationView.runtime.today") :
    date.toDateString() === tomorrow.toDateString() ? text("automationView.runtime.tomorrow") : date.toLocaleDateString(locale, { month: "numeric", day: "numeric" });
  return `${prefix} ${date.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" })} · ${frequencyLabel}`;
}
