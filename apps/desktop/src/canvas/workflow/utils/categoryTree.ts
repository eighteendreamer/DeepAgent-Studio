import type { LucideIcon } from "lucide-react";
import {
  User, Mountain, Package, Palette, Image, Wrench,
  FileText, Presentation, Trees,
  Sparkles, LayoutGrid, Home, Paintbrush,
  Ruler, BarChart3, LayoutDashboard, Lightbulb,
  Sun, Brush, RotateCcw, PenTool,
  Building2, TreePine, Map, Sofa, Hammer,
  Folder, Box,
} from "lucide-react";

export interface CategoryNode {
  key: string;
  labelKey: string;
  icon: LucideIcon;
  children?: CategoryNode[];
}

export const CATEGORY_TREE: CategoryNode[] = [
  { key: "character", labelKey: "canvas.categoryLabels.character", icon: User },
  { key: "scene", labelKey: "canvas.categoryLabels.scene", icon: Mountain },
  { key: "product", labelKey: "canvas.categoryLabels.product", icon: Package },
  { key: "art", labelKey: "canvas.categoryLabels.art", icon: Palette },
  { key: "poster", labelKey: "canvas.categoryLabels.poster", icon: Image },
  {
    key: "tool", labelKey: "canvas.categoryLabels.tool", icon: Wrench,
    children: [
      { key: "wechat_cover", labelKey: "canvas.categoryLabels.wechat_cover", icon: FileText },
      { key: "ppt_template", labelKey: "canvas.categoryLabels.ppt_template", icon: Presentation },
    ],
  },
  {
    key: "environment_design", labelKey: "canvas.categoryLabels.environment_design", icon: Trees,
    children: [
      {
        key: "effect_rendering", labelKey: "canvas.categoryLabels.effect_rendering", icon: Sparkles,
        children: [
          { key: "arch_render", labelKey: "canvas.categoryLabels.arch_render", icon: Building2 },
          { key: "interior_render", labelKey: "canvas.categoryLabels.interior_render", icon: Home },
          { key: "landscape_render", labelKey: "canvas.categoryLabels.landscape_render", icon: TreePine },
          { key: "planning_render", labelKey: "canvas.categoryLabels.planning_render", icon: Map },
        ],
      },
      {
        key: "masterplan_coloring", labelKey: "canvas.categoryLabels.masterplan_coloring", icon: LayoutGrid,
        children: [
          { key: "arch_masterplan", labelKey: "canvas.categoryLabels.arch_masterplan", icon: Building2 },
          { key: "landscape_masterplan", labelKey: "canvas.categoryLabels.landscape_masterplan", icon: TreePine },
          { key: "planning_masterplan", labelKey: "canvas.categoryLabels.planning_masterplan", icon: Map },
        ],
      },
      {
        key: "floorplan_coloring", labelKey: "canvas.categoryLabels.floorplan_coloring", icon: Home,
        children: [
          { key: "home_floorplan", labelKey: "canvas.categoryLabels.home_floorplan", icon: Home },
          { key: "commercial_floorplan", labelKey: "canvas.categoryLabels.commercial_floorplan", icon: Building2 },
        ],
      },
      {
        key: "style_transfer", labelKey: "canvas.categoryLabels.style_transfer", icon: Paintbrush,
        children: [
          { key: "facade_transfer", labelKey: "canvas.categoryLabels.facade_transfer", icon: Building2 },
          { key: "atmosphere_transfer", labelKey: "canvas.categoryLabels.atmosphere_transfer", icon: Sun },
          { key: "interior_element_transfer", labelKey: "canvas.categoryLabels.interior_element_transfer", icon: Sofa },
          { key: "plan_style_transfer", labelKey: "canvas.categoryLabels.plan_style_transfer", icon: LayoutGrid },
        ],
      },
      {
        key: "section_elevation", labelKey: "canvas.categoryLabels.section_elevation", icon: Ruler,
        children: [
          { key: "elevation", labelKey: "canvas.categoryLabels.elevation", icon: Building2 },
          { key: "section", labelKey: "canvas.categoryLabels.section", icon: Ruler },
          { key: "section_perspective", labelKey: "canvas.categoryLabels.section_perspective", icon: PenTool },
        ],
      },
      {
        key: "analysis_diagram", labelKey: "canvas.categoryLabels.analysis_diagram", icon: BarChart3,
        children: [
          { key: "site_analysis", labelKey: "canvas.categoryLabels.site_analysis", icon: Map },
          { key: "building_analysis", labelKey: "canvas.categoryLabels.building_analysis", icon: Building2 },
          { key: "interior_analysis", labelKey: "canvas.categoryLabels.interior_analysis", icon: Home },
          { key: "landscape_analysis", labelKey: "canvas.categoryLabels.landscape_analysis", icon: TreePine },
          { key: "planning_analysis", labelKey: "canvas.categoryLabels.planning_analysis", icon: Map },
        ],
      },
      {
        key: "board_design", labelKey: "canvas.categoryLabels.board_design", icon: LayoutDashboard,
        children: [
          { key: "arch_board", labelKey: "canvas.categoryLabels.arch_board", icon: Building2 },
          { key: "interior_board", labelKey: "canvas.categoryLabels.interior_board", icon: Home },
          { key: "landscape_board", labelKey: "canvas.categoryLabels.landscape_board", icon: TreePine },
          { key: "planning_board", labelKey: "canvas.categoryLabels.planning_board", icon: Map },
        ],
      },
      {
        key: "inspiration_generation", labelKey: "canvas.categoryLabels.inspiration_generation", icon: Lightbulb,
        children: [
          { key: "arch_inspiration", labelKey: "canvas.categoryLabels.arch_inspiration", icon: Building2 },
          { key: "facade_inspiration", labelKey: "canvas.categoryLabels.facade_inspiration", icon: Building2 },
          { key: "home_inspiration", labelKey: "canvas.categoryLabels.home_inspiration", icon: Home },
          { key: "interior_inspiration", labelKey: "canvas.categoryLabels.interior_inspiration", icon: Sofa },
          { key: "landscape_inspiration", labelKey: "canvas.categoryLabels.landscape_inspiration", icon: TreePine },
        ],
      },
      {
        key: "ambience_transformation", labelKey: "canvas.categoryLabels.ambience_transformation", icon: Sun,
        children: [
          { key: "light_shadow", labelKey: "canvas.categoryLabels.light_shadow", icon: Sun },
          { key: "color_tone", labelKey: "canvas.categoryLabels.color_tone", icon: Palette },
          { key: "time_transform", labelKey: "canvas.categoryLabels.time_transform", icon: Sun },
          { key: "season_transform", labelKey: "canvas.categoryLabels.season_transform", icon: TreePine },
          { key: "weather_transform", labelKey: "canvas.categoryLabels.weather_transform", icon: Sun },
        ],
      },
      {
        key: "art_style_conversion", labelKey: "canvas.categoryLabels.art_style_conversion", icon: Brush,
        children: [
          { key: "illustration_style", labelKey: "canvas.categoryLabels.illustration_style", icon: Brush },
          { key: "collage_style", labelKey: "canvas.categoryLabels.collage_style", icon: LayoutGrid },
          { key: "line_art_style", labelKey: "canvas.categoryLabels.line_art_style", icon: PenTool },
          { key: "white_model_style", labelKey: "canvas.categoryLabels.white_model_style", icon: Box },
          { key: "model_style", labelKey: "canvas.categoryLabels.model_style", icon: Box },
          { key: "competition_style", labelKey: "canvas.categoryLabels.competition_style", icon: Folder },
        ],
      },
      {
        key: "view_transform", labelKey: "canvas.categoryLabels.view_transform", icon: RotateCcw,
        children: [
          { key: "plan_aerial", labelKey: "canvas.categoryLabels.plan_aerial", icon: Map },
          { key: "perspective_view", labelKey: "canvas.categoryLabels.perspective_view", icon: PenTool },
          { key: "home_plan_3d", labelKey: "canvas.categoryLabels.home_plan_3d", icon: Home },
          { key: "three_view", labelKey: "canvas.categoryLabels.three_view", icon: Ruler },
        ],
      },
      {
        key: "scheme_design", labelKey: "canvas.categoryLabels.scheme_design", icon: PenTool,
        children: [
          { key: "arch_scheme", labelKey: "canvas.categoryLabels.arch_scheme", icon: Building2 },
          { key: "landscape_scheme", labelKey: "canvas.categoryLabels.landscape_scheme", icon: TreePine },
          { key: "planning_scheme", labelKey: "canvas.categoryLabels.planning_scheme", icon: Map },
          { key: "interior_scheme", labelKey: "canvas.categoryLabels.interior_scheme", icon: Sofa },
        ],
      },
      { key: "old_house_renovation", labelKey: "canvas.categoryLabels.old_house_renovation", icon: Hammer },
      { key: "interior_decoration", labelKey: "canvas.categoryLabels.interior_decoration", icon: Sofa },
      { key: "local_modification", labelKey: "canvas.categoryLabels.local_modification", icon: PenTool },
    ],
  },
  { key: "other", labelKey: "canvas.categoryLabels.other", icon: Package },
];

// Flatten tree to get all leaf keys
export function getAllCategoryKeys(nodes: CategoryNode[]): string[] {
  const keys: string[] = [];
  for (const node of nodes) {
    if (node.children && node.children.length > 0) {
      keys.push(...getAllCategoryKeys(node.children));
    } else {
      keys.push(node.key);
    }
  }
  return keys;
}

// Find node by key
export function findCategoryNode(nodes: CategoryNode[], key: string): CategoryNode | null {
  for (const node of nodes) {
    if (node.key === key) return node;
    if (node.children) {
      const found = findCategoryNode(node.children, key);
      if (found) return found;
    }
  }
  return null;
}

// Get breadcrumb path for a category key
export function getCategoryPath(nodes: CategoryNode[], key: string, path: CategoryNode[] = []): CategoryNode[] | null {
  for (const node of nodes) {
    const currentPath = [...path, node];
    if (node.key === key) return currentPath;
    if (node.children) {
      const found = getCategoryPath(node.children, key, currentPath);
      if (found) return found;
    }
  }
  return null;
}
