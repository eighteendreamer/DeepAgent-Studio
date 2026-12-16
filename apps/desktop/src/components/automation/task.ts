import type { ScheduledTask } from "../../api";

export const periods = [
  ["每天", "* * *"], ["工作日", "* * 1-5"],
  ...Array.from("一二三四五六日", (day, i) => ["每周" + day, "* * " + (i + 1) % 7]),
  ["每月 1 日", "1 * *"],
];
export type Task = ScheduledTask & {
  summary?: boolean;
  preview: boolean;
  title: string;
  paused?: boolean;
  draft: string;
};

export const projectLabel = (path?: string | null) => path?.split(/[\\/]/).filter(Boolean).pop() || path || "跟随当前项目";
export const effortLabel = (value?: string) => ({
  low: "低", medium: "中", high: "高", xhigh: "很高", max: "最高", minimal: "最低", off: "关闭",
} as Record<string,string>)[value || ""] || value || "默认";

export function fromSchedule(schedule: ScheduledTask, preview = false): Task {
  return { ...schedule, preview, title: schedule.title || schedule.prompt.trim().split("\n")[0].slice(0, 48),
    draft: "" };
}

export function describe(task: Pick<Task, "cron" | "recurring">) {
  const [minute, hour, ...rest] = task.cron.trim().split(/\s+/);
  const period = periods.find(([, rule]) => rule === rest.join(" "))?.[0];
  const simple = period && /^\d+$/.test(hour) && /^\d+$/.test(minute) && +hour < 24 && +minute < 60;
  const time = simple ? hour.padStart(2,"0") + ":" + minute.padStart(2,"0") : "";
  const frequency = !task.recurring ? "仅一次" : simple ? period : "自定义";
  return { time, frequency, schedule: simple && task.recurring ? frequency + " " + time : task.cron + (task.recurring ? "" : " · 仅一次") };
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
    if (frequency === "每天" || (frequency === "工作日" && day > 0 && day < 6)
      || (frequency === "每月 1 日" && candidate.getDate() === 1) || weekday === String(day)) return +candidate;
  }
  return null;
}

export function runLabel(task: Pick<Task,"lastRun">) {
  const run = task.lastRun;
  if (!run) return "";
  if (!run.finished) return "执行中";
  return ({succeeded:"已完成",completed:"已完成",cancelled:"已取消",canceled:"已取消",failed:"执行失败",interrupted:"已中断"} as Record<string,string>)[run.state.toLowerCase()] || run.state;
}

export function subtitle(task: Task) {
  if (task.archived) return "已归档";
  if (task.exhausted) return "计划已结束";
  const { frequency } = describe(task);
  if (task.paused) return "已暂停 · " + frequency;
  if (!task.nextRunAt) return describe(task).schedule;
  const date = new Date(task.nextRunAt);
  const today = new Date(), tomorrow = new Date();
  tomorrow.setDate(today.getDate() + 1);
  const prefix = date.toDateString() === today.toDateString() ? "今天" :
    date.toDateString() === tomorrow.toDateString() ? "明天" : (date.getMonth()+1) + "月" + date.getDate() + "日";
  return prefix + " " + date.toTimeString().slice(0,5) + " · " + frequency;
}
