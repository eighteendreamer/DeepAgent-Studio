import i18n from "../../../i18n";
import type { NodeConfigSchema } from "../types";

export interface ConfigIssue { path: string; message: string }

export function reconcileArrayKeys(previous: unknown[], keys: string[], next: unknown[]): string[] {
  const claimed = new Set<number>();
  return next.map((value) => {
    const index = previous.findIndex((entry, i) => !claimed.has(i) && Object.is(entry, value));
    if (index < 0) return crypto.randomUUID();
    claimed.add(index);
    return keys[index];
  });
}

export function createSchemaValue(schema: NodeConfigSchema): unknown {
  if (schema.default !== undefined) return structuredClone(schema.default);
  if (schema.format === "uuid") return crypto.randomUUID();
  if (schema.enum?.length) return schema.enum[0];
  if (schema.type === "object") {
    return Object.fromEntries(Object.entries(schema.properties ?? {}).flatMap(([key, child]) =>
      child.default !== undefined || child.format === "uuid" || schema.required?.includes(key)
        ? [[key, createSchemaValue(child)]] : [],
    ));
  }
  if (schema.type === "array") return [];
  if (schema.type === "boolean") return false;
  if (schema.type === "number" || schema.type === "integer") return schema.minimum ?? 0;
  return "";
}

export function validateSchemaValue(schema: NodeConfigSchema, value: unknown, path = ""): ConfigIssue[] {
  if (value === undefined) return [];
  const issue = (message: string): ConfigIssue[] => [{ path, message }];
  const actualType = Array.isArray(value) ? "array" : value === null ? "null" : typeof value;
  if (schema.type && !(schema.type === "integer" ? Number.isInteger(value) : actualType === schema.type)) {
    return issue(i18n.t("canvas.nodeSchema.expectedType", { type: schema.type }));
  }
  if (schema.enum && !schema.enum.some((entry) => entry === value)) return issue(i18n.t("canvas.nodeSchema.invalidOption"));
  if (typeof value === "number") {
    if (!Number.isFinite(value)) return issue(i18n.t("canvas.nodeSchema.finite"));
    if (schema.minimum !== undefined && value < schema.minimum) return issue(i18n.t("canvas.nodeSchema.atLeast", { limit: schema.minimum }));
    if (schema.maximum !== undefined && value > schema.maximum) return issue(i18n.t("canvas.nodeSchema.atMost", { limit: schema.maximum }));
  }
  if (typeof value === "string") {
    if (schema.minLength !== undefined && value.length < schema.minLength) return issue(i18n.t("canvas.nodeSchema.minChars", { limit: schema.minLength }));
    if (schema.pattern && !new RegExp(schema.pattern).test(value)) return issue(i18n.t("canvas.nodeSchema.invalidFormat"));
  }
  if (Array.isArray(value)) {
    const issues = schema.minItems !== undefined && value.length < schema.minItems ? issue(i18n.t("canvas.nodeSchema.minItems", { limit: schema.minItems })) : [];
    if (schema.maxItems !== undefined && value.length > schema.maxItems) issues.push(...issue(i18n.t("canvas.nodeSchema.maxItems", { limit: schema.maxItems })));
    const names = new Set<string>();
    value.forEach((entry, index) => {
      if (schema["x-widget"] !== "documents" && entry && typeof entry === "object" && typeof entry.name === "string" && entry.name) {
        if (names.has(entry.name)) issues.push({ path: `${path}.${index}.name`, message: i18n.t("canvas.nodeSchema.duplicate") });
        names.add(entry.name);
      }
      if (schema.items) issues.push(...validateSchemaValue(schema.items, entry, `${path}.${index}`));
    });
    return issues;
  }
  if (value !== null && typeof value === "object") {
    const record = value as Record<string, unknown>;
    const issues: ConfigIssue[] = [];
    for (const key of schema.required ?? []) {
      if (!Object.prototype.hasOwnProperty.call(record, key) || record[key] === undefined) {
        issues.push({ path: path ? `${path}.${key}` : key, message: i18n.t("canvas.nodeSchema.requiredField") });
      }
    }
    for (const [key, child] of Object.entries(schema.properties ?? {})) {
      const condition = child["x-visible-when"];
      if (condition && record[condition.field] !== condition.value) continue;
      issues.push(...validateSchemaValue(child, record[key], path ? `${path}.${key}` : key));
    }
    for (const [key, entry] of Object.entries(record)) {
      if (Object.prototype.hasOwnProperty.call(schema.properties ?? {}, key)) continue;
      const childPath = path ? `${path}.${key}` : key;
      if (schema.additionalProperties === false) issues.push({ path: childPath, message: i18n.t("canvas.nodeSchema.unsupportedField") });
      else if (typeof schema.additionalProperties === "object") issues.push(...validateSchemaValue(schema.additionalProperties, entry, childPath));
    }
    return issues;
  }
  return [];
}
