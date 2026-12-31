import i18n from "../../../i18n";
import { CREATIVE_NODE_PICKER_CATEGORIES, creativeNodeLabel, type CreativeNodeData } from "../types";

function categoryOf(data: CreativeNodeData) {
  return CREATIVE_NODE_PICKER_CATEGORIES.find(({ key }) => key === (data.creativeCategoryKey ?? data.creativeActionKey));
}

export function creativeCategoryLabel(data: CreativeNodeData) {
  const category = categoryOf(data);
  return category ? i18n.t(`canvas.picker.categories.${category.key}`)
    : data.creativeCategory ?? i18n.t("canvas.creativeNodes.creative");
}

export function creativeActionLabel(data: CreativeNodeData) {
  const category = categoryOf(data);
  const key = data.creativeActionKey;
  if (key === "image-to-prompt-input") return i18n.t("canvas.picker.options.image-to-prompt");
  if (key === "category-picker") return i18n.t("canvas.picker.chooseType");
  if (category && key === category.key) return creativeCategoryLabel(data);
  const option = category?.options?.find(item => item.key === key)
    ?? category?.optionGroups?.flatMap(group => group.options).find(item => item.key === key);
  return option ? i18n.t(option.labelKey ?? `canvas.picker.options.${option.key}`) : data.creativeAction;
}

// Old graphs store the original Chinese default or the picker text in the language
// used at creation time. Leave file names and independent user titles untouched.
export function creativeDisplayLabel(data: CreativeNodeData) {
  if (typeof data.sourceFileName === "string" && data.label === data.sourceFileName.replace(/\.[^.]+$/, "")) return data.label;
  if (data.kind === "category-picker" && data.label === data.creativeCategory) return creativeCategoryLabel(data);
  if (data.creativeAction && data.label === data.creativeAction) return creativeActionLabel(data) ?? data.label;
  if (data.label && data.label === creativeNodeLabel(data.kind, "zh")) return creativeNodeLabel(data.kind);
  return data.label ?? i18n.t("canvas.nodeSchema.node");
}
