type Translate = (key: string) => string;

export function normalizeSshError(
  error: string | null | undefined,
  t: Translate,
): string {
  const raw = (error ?? "").trim();
  if (!raw) return t("settings.connections.errors.generic");

  const lower = raw.toLowerCase();
  if (lower.includes("ssh inactivity timeout")) return t("settings.connections.timing.inactivityExpired");
  if (lower.includes("ssh keepalive response limit exceeded")) return t("settings.connections.timing.keepaliveExpired");
  if (lower.includes("ssh host key verification failed")) {
    const guidance = t("settings.connections.hostKeyError");
    return raw.startsWith(`${guidance} `) ? raw : `${guidance} ${raw}`;
  }
  if (
    lower.includes("os error 10061") ||
    lower.includes("connection refused") ||
    raw.includes("积极拒绝")
  ) {
    return t("settings.connections.errors.refused");
  }
  if (
    lower.includes("timed out") ||
    lower.includes("timeout") ||
    raw.includes("超时")
  ) {
    return t("settings.connections.errors.timeout");
  }
  if (
    lower.includes("permission denied") ||
    lower.includes("authentication failed") ||
    raw.includes("认证失败") ||
    raw.includes("密码")
  ) {
    return t("settings.connections.errors.auth");
  }
  if (
    lower.includes("could not resolve") ||
    lower.includes("name or service not known") ||
    lower.includes("nodename nor servname provided") ||
    raw.includes("无法解析")
  ) {
    return t("settings.connections.errors.resolve");
  }
  if (lower.includes("no route to host") || raw.includes("不可达")) {
    return t("settings.connections.errors.unreachable");
  }

  const cleaned = raw
    .replace(/^internal error:\s*/i, "")
    .replace(/^ssh error occurr?ed:\s*/i, "")
    .replace(/^ssh error:\s*/i, "")
    .trim();

  return cleaned || t("settings.connections.errors.generic");
}
