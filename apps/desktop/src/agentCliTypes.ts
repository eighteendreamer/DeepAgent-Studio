export interface AgentCliInstallation {
  cli_id: string;
  path: string;
  version: string | null;
  source: "path" | "known_location";
  probe_status: "detected" | "probe_failed";
  checked_at: number;
}

export interface AgentCliEntry {
  id: string;
  name: string;
  command: string;
  description: string;
  protocol: string;
  website: string;
  keywords: string[];
  declared_capabilities: string[];
  enabled: boolean;
  installations: AgentCliInstallation[];
}

export interface AgentCliStatus {
  plugin_enabled: boolean;
  refreshing: boolean;
  checked_at: number | null;
  last_error: string | null;
  entries: AgentCliEntry[];
}
