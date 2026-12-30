import english from "../../locales/en.json";

const tools: Record<string, string> = english.chatView.tools;

export function toolLabel(type: string) {
  return tools[type] ?? type;
}

export function toolDescription(type: string) {
  return tools[`${type}Desc`] ?? "";
}

function normalizeToolText(value: string) {
  return value
    .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
    .replace(/[\s-]+/g, "_")
    .toLowerCase();
}

export function explicitLabel(value: string | undefined, type: string, suffix = "") {
  if (!value || value.startsWith("chatView.")) return "";
  const normalized = normalizeToolText(value);
  const fallback = normalizeToolText(suffix ? toolDescription(type) : toolLabel(type));
  const key = suffix ? `${type}${suffix}` : type;
  if (normalized === normalizeToolText(key) || normalized === fallback) return "";
  if (!suffix && type === "chat" && normalized === "side_chat") return "";
  if (!suffix && type === "recording" && normalized === "meeting_recorder") return "";
  return value;
}
