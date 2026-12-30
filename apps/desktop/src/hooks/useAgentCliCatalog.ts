import { useEffect, useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { getInvoke, isTauri, PLUGINS_CHANGED_EVENT } from "../api";
import { createAgentCliController } from "../agentCliState";
import i18n from "../i18n";
import type { AgentCliStatus } from "../agentCliTypes";

function invoke(command: string, args?: Record<string, unknown>): Promise<AgentCliStatus> {
  const transport = getInvoke();
  if (!transport) return Promise.reject(new Error(i18n.t("desktopHost.operation", { action: i18n.t("desktopHost.agent") })));
  return transport<AgentCliStatus>(command, args);
}

export const agentCliController = createAgentCliController({
  read: () => invoke("agent_cli_status"),
  refresh: () => invoke("agent_cli_refresh"),
  setEnabled: (id, enabled) => invoke("agent_cli_set_enabled", { id, enabled }),
});

let listening = false;
function startListening() {
  if (listening) return;
  listening = true;
  const reload = () => { void agentCliController.reload().catch(() => {}); };
  window.addEventListener(PLUGINS_CHANGED_EVENT, reload);
  if (isTauri()) void listen("agent-cli:changed", reload).catch(error => {
    console.warn("agent CLI status subscription failed", error);
  });
}

export function useAgentCliCatalog() {
  const state = useSyncExternalStore(agentCliController.subscribe, agentCliController.getSnapshot, agentCliController.getSnapshot);
  useEffect(() => {
    startListening();
    void agentCliController.load().catch(() => {});
  }, []);
  return state;
}
