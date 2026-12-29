import type { ComponentType } from "react";
import { deferredPage } from "../DeferredPage";
import type { ContextUsageSnapshot, Project } from "../../types";

const loaders = {
  usage: () => import("./UsageSettings").then(module => ({ default: module.UsageSettings })),
  general: () => import("./GeneralSettings").then(module => ({ default: module.GeneralSettings })),
  appearance: () => import("./AppearanceSettings").then(module => ({ default: module.AppearanceSettings })),
  pet: () => import("./PetSettings").then(module => ({ default: module.PetSettings })),
  config: () => import("./ConfigSettings").then(module => ({ default: module.ConfigSettings })),
  models: () => import("./ModelsSettings").then(module => ({ default: module.ModelsSettings })),
  personalize: () => import("./PersonalizeSettings").then(module => ({ default: module.PersonalizeSettings })),
  shortcuts: () => import("./ShortcutsSettings").then(module => ({ default: module.ShortcutsSettings })),
  resources: () => import("./RuntimeResourceSettings").then(module => ({ default: module.RuntimeResourceSettings })),
  system: () => import("./SystemManagementSettings").then(module => ({ default: module.SystemManagementSettings })),
  mcp: () => import("./MCPSettings").then(module => ({ default: module.MCPSettings })),
  hooks: () => import("./HooksSettings").then(module => ({ default: module.HooksSettings })),
  connections: () => import("./ConnectionsSettings").then(module => ({ default: module.ConnectionsSettings })),
  git: () => import("./GitSettings").then(module => ({ default: module.GitSettings })),
  env: () => import("./EnvSettings").then(module => ({ default: module.EnvSettings })),
  browser: () => import("./BrowserSettings").then(module => ({ default: module.BrowserSettings })),
  computer: () => import("./ComputerSettings").then(module => ({ default: module.ComputerSettings })),
  subagents: () => import("./SubagentSettings").then(module => ({ default: module.SubagentSettings })),
  project_map_debug: () => import("./ProjectMapDebugSettings").then(module => ({ default: module.ProjectMapDebugSettings })),
  archive: () => import("./ArchiveSettings").then(module => ({ default: module.ArchiveSettings })),
  about: () => import("./AboutSettings").then(module => ({ default: module.AboutSettings })),
};

export type SettingsCategory = keyof typeof loaders;

export function settingsCategory(id: string): SettingsCategory {
  if (id === "worktree") return "git";
  return Object.prototype.hasOwnProperty.call(loaders, id) ? id as SettingsCategory : "general";
}

export function preloadSettingsCategory(id: string) {
  if (id === "plugin-settings-schema") return Promise.resolve();
  return settingsCategories[settingsCategory(id)].preload();
}

export type SettingsCategoryProps = {
  contextUsage?: ContextUsageSnapshot | null;
  onOpenResources?: () => void;
  projects?: Project[];
  onAddProject?: (path: string) => Promise<void>;
  onCreatePet?: () => void;
  openSshCreateRequest?: number;
};
type CategoryPage = ComponentType<SettingsCategoryProps & { categoryTitle?: string }> & { preload: () => Promise<unknown> };
export const settingsCategories: Record<string, CategoryPage> = Object.fromEntries(
  Object.entries(loaders).map(([id, load]) => [id, deferredPage<SettingsCategoryProps>(load, `settings.tabs.${id}`)]),
);
