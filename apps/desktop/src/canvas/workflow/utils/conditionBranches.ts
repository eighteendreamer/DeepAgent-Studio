import i18n from "../../../i18n";
// v1 local projection of the same branch policy compiled into the Rust kernel.
// No condition evaluation or second execution path belongs in this module.
import * as policy from "../../../../../../crates/deepagent-runtime/src/workflow/condition-branches.v1.json";

export function conditionBranchContract(conditions: unknown) {
  if (policy.version !== 1 || !Array.isArray(conditions) || conditions.length === 0) {
    throw new Error("ConditionConfigInvalid: " + i18n.t("canvas.workflowErrors.branchRequired"));
  }
  const ids = new Set<string>();
  const cases = conditions.map((group: unknown) => {
    const id = group && typeof group === "object" ? (group as { id?: unknown }).id : undefined;
    // Same existing graph ID grammar; raw values never appear in diagnostics.
    if (typeof id !== "string" || !/^[A-Za-z0-9_-]{1,100}$/.test(id)) {
      throw new Error("ConditionConfigInvalid: " + i18n.t("canvas.workflowErrors.branchFormat"));
    }
    if (policy.reserved.includes(id) && !(conditions.length === 1 && id === policy.single_case.id)) {
      throw new Error("ConditionConfigInvalid: " + i18n.t("canvas.workflowErrors.branchReserved"));
    }
    if (ids.has(id)) throw new Error("ConditionConfigInvalid: " + i18n.t("canvas.workflowErrors.branchDuplicate"));
    ids.add(id);
    return conditions.length === 1 ? { ...policy.single_case } : { id, label: id.toUpperCase() };
  });
  return { version: policy.version, cases, fallback: { ...policy.fallback } };
}

/** Incomplete editor configurations stay editable, with an explicit error and no misleading ports. */
export function conditionBranchView(conditions: unknown) {
  try {
    const contract = conditionBranchContract(conditions);
    return { handles: [...contract.cases, contract.fallback], error: null };
  } catch (error) {
    return { handles: [], error: error instanceof Error ? error.message : i18n.t("canvas.workflowErrors.branchInvalid") };
  }
}
