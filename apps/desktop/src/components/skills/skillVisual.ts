import { Box, Code, GitBranch, Globe, Layers, PenLine, Server, Terminal, type LucideIcon } from "lucide-react";
import type { Skill } from "../../types";

const visuals: Record<string, { icon: LucideIcon; bg: string }> = {
  "agent-browser": { icon: Globe, bg: "bg-gray-100 text-gray-600" },
  "code-review-skill": { icon: Code, bg: "bg-purple-100 text-purple-600" },
  "mcp-builder": { icon: Server, bg: "bg-indigo-100 text-indigo-600" },
  "planning-with-files": { icon: PenLine, bg: "bg-blue-100 text-blue-600" },
  "rust-backend-review": { icon: GitBranch, bg: "bg-orange-100 text-orange-600" },
  "ui-ux-pro-max-skill": { icon: Layers, bg: "bg-green-100 text-green-600" },
  "webapp-testing": { icon: Terminal, bg: "bg-yellow-100 text-yellow-700" },
};

export function visualFor(skill: Skill) {
  return visuals[skill.id] ?? { icon: Box, bg: "bg-gray-100 text-gray-600" };
}
