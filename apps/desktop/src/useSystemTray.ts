import { useEffect, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { hasDownloadedUpdate, installDownloadedUpdate } from "./update";
import type { SessionSummary } from "./types";

type Navigation = "new" | "feedback" | { session: string };

export function trayRows(sessions: SessionSummary[], onboarding: boolean, untitled: string, chat: string) {
  if (onboarding) return [];
  return [...sessions].sort((a, b) => b.updated_at - a.updated_at).map(({ id, title, project }) => ({
    id, title: title?.trim() || untitled, project: project?.trim() || chat,
  }));
}

export async function finishTrayExit() {
  let updateFailed = false;
  try {
    if (hasDownloadedUpdate()) updateFailed = !await installDownloadedUpdate();
  } finally {
    await invoke("tray_finish_exit", { updateFailed });
  }
}

export function useSystemTray(onboarding: boolean, sessions: SessionSummary[], navigate: (action: Navigation) => void) {
  const { t } = useTranslation();
  const main = isTauri() && getCurrentWebview().label === "main";
  const current = useRef({ onboarding, navigate, sessions });
  useLayoutEffect(() => { current.current = { onboarding, navigate, sessions }; });

  useEffect(() => {
    if (!main) return;
    let disposed = false;
    const listener = getCurrentWebview().listen<Navigation | "exit">("deepagent:tray-action", ({ payload }) => {
      if (disposed) return;
      if (payload === "exit") {
        void finishTrayExit().catch(() => console.error("Tray exit acknowledgement failed"));
        return;
      }
      const state = current.current;
      if (state.onboarding) return;
      if (typeof payload === "object" && !state.sessions.some(row => row.id === payload.session)) return;
      state.navigate(payload);
    });
    void listener.catch(() => console.error("Tray action subscription failed"));
    return () => {
      disposed = true;
      void listener.then(stop => stop(), () => {});
    };
  }, [main]);

  const previous = useRef("");
  useEffect(() => {
    if (!main) return;
    const labels = {
      recent: t("sidebar.recent"), more: t("sidebar.more"), new_chat: t("tray.new"),
      feedback: t("settings.shortcuts.feedback"), exit: t("tray.exit"), show: t("tray.show"),
    };
    const rows = trayRows(sessions, onboarding, t("tray.untitled"), t("chatView.chat"));
    // Changes to pinning or timestamps alone need no native menu rebuild.
    const key = JSON.stringify({ labels, rows });
    if (previous.current === key) return;
    previous.current = key;
    void invoke<boolean>("tray_sync", { labels, rows }).then(available => {
      if (!available) console.warn("System tray unavailable, using normal window close");
    }).catch(() => {
      previous.current = "";
      console.error("Tray menu synchronization failed");
    });
  }, [main, onboarding, sessions, t]);
}
