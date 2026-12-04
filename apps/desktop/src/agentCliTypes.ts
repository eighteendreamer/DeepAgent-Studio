export interface AgentCliInstallation {
  cli_id: string;
  path: string;
  version: string | null;
  source: "path" | "known_location" | "managed";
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
  category?: string;
  install_mode?: "managed" | "official_site";
  version_args?: string[];
  logo?: string | null;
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
  management_available: boolean;
  operations: AgentCliManagementProgress[];
}

export interface AgentCliManagementLog {sequence: number; timestamp_ms: number; message: string}
export interface AgentCliManagementProgress {cli_id: string; phase: string; downloaded: number; total: number | null; logs?: AgentCliManagementLog[]}
export interface AgentCliManagementRequest {
  cli_id: string;
  operation: "install" | "update" | "uninstall";
  installation_id?: string;
  remove_scope?: "keep_data" | "full";
  include_shared_data?: boolean;
}
export interface AgentCliManagementPreview {
  id: string; cli_id: string; operation: AgentCliManagementRequest["operation"];
  version: string | null; source: string | null;
  items: {path: string; kind: string; shared: boolean; selected: boolean}[];
  blockers: string[]; warnings: string[];
}
export interface AgentCliManagementOutcome {
  logs?: AgentCliManagementLog[];
  installed: AgentCliInstallation[]; removed_paths: string[];
  removed: string[]; preserved: string[]; failed: string[]; notes: string[];
}
