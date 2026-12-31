import { useEffect, useRef, useState } from "react";
import { Plus, X } from "lucide-react";
import { Button } from "../../../components/shadcn/button";
import type { NodeConfigSchema, ProfessionalNodeData } from "../types";
import { getNodeConfigIssues, getNodeDefinition } from "../utils/nodeRegistry";
import { createSchemaValue, reconcileArrayKeys, validateSchemaValue } from "../utils/configSchema";
import { scenarioModelOptions, useCanvasSettingsStore } from "../store/canvasSettingsStore";
import { CANVAS_BUTTON_CLASS, CanvasField, CanvasInput, CanvasSelect, CanvasTextarea } from "./CanvasFields";
import { VariablePicker } from "./VariablePicker";
import { NodeOutputPanel } from "./NodeOutputPanel";
import { DocumentAttachments } from "./DocumentAttachments";
import { useTranslation } from "react-i18next";

type EditorProps = {
  nodeId: string;
  path: string;
  schema: NodeConfigSchema;
  value: unknown;
  onChange: (value: unknown) => void;
};

function JsonEditor({ value, onChange, schema, path }: EditorProps) {
  const { t } = useTranslation();
  const serialized = value === undefined ? "" : JSON.stringify(value, null, 2);
  const [draft, setDraft] = useState(serialized);
  const [invalid, setInvalid] = useState<"syntax" | { value: unknown } | null>(null);
  const error = invalid === "syntax" ? t("canvas.schemaConfig.invalidJson")
    : invalid && validateSchemaValue(schema, invalid.value)[0]?.message;
  useEffect(() => { setDraft(serialized); setInvalid(null); }, [serialized]);
  return <>
    <CanvasTextarea id={path} aria-label={schema.title} aria-invalid={!!error} className="font-mono" style={{ minHeight: 72 }} value={draft} placeholder="JSON" onChange={(event) => {
      const next = event.target.value;
      setDraft(next);
      if (!next.trim()) { setInvalid(null); onChange(undefined); return; }
      let parsed: unknown;
      try {
        parsed = JSON.parse(next);
      } catch {
        setInvalid("syntax");
        return;
      }
      if (validateSchemaValue(schema, parsed).length) { setInvalid({ value: parsed }); return; }
      setInvalid(null);
      onChange(parsed);
    }} />
    {error && <p role="alert" className="text-[11px] text-red-300">{error}</p>}
  </>;
}

function ModelEditor({ schema, value, onChange, path }: EditorProps) {
  const { t } = useTranslation();
  const providers = useCanvasSettingsStore((state) => state.providers);
  const current = String(value ?? "");
  const scenario = schema["x-model-scenario"] ?? "text";
  const options = scenarioModelOptions(providers, scenario, current || undefined);
  const defaultLabel = scenario === "embedding" ? t("canvas.schemaConfig.defaultEmbeddingModel") : t("canvas.schemaConfig.defaultTextModel");
  return <CanvasSelect id={path} label={schema.title} value={current} onChange={onChange} options={[{ value: "", label: defaultLabel }, ...options]} />;
}

function ArrayEditor(props: EditorProps) {
  const { t } = useTranslation();
  const { schema, value, path, onChange } = props;
  const entries = Array.isArray(value) ? value : [];
  const identity = useRef<{ entries: unknown[]; keys: string[] }>({ entries: [], keys: [] });
  if (identity.current.entries !== entries) {
    identity.current = { entries, keys: reconcileArrayKeys(identity.current.entries, identity.current.keys, entries) };
  }
  const keys = identity.current.keys;
  const update = (next: unknown[], nextKeys: string[]) => {
    identity.current = { entries: next, keys: nextKeys };
    onChange(next);
  };
  return (
    <div className="flex flex-col gap-1.5">
      {entries.map((entry, index) => (
        <div key={keys[index]} className="flex min-w-0 items-start gap-1 border-l border-white/10 pl-2">
          <div className="min-w-0 flex-1">
            <SchemaEditor {...props} schema={schema.items ?? {}} value={entry} path={`${path}.${index}`}
              onChange={(next) => update(entries.map((current, i) => i === index ? next : current), keys)} />
          </div>
          <Button size="icon" variant="ghost" className={`${CANVAS_BUTTON_CLASS} !size-7 !rounded-lg !p-0`}
            aria-label={t("canvas.schemaConfig.removeItem", { label: schema.title ?? t("canvas.schemaConfig.item"), index: index + 1 })}
            onClick={() => update(entries.filter((_, i) => i !== index), keys.filter((_, i) => i !== index))}>
            <X className="h-4 w-4" />
          </Button>
        </div>
      ))}
      <Button variant="ghost" size="sm" className={`${CANVAS_BUTTON_CLASS} self-start`}
        onClick={() => update([...entries, createSchemaValue(schema.items ?? {})], [...keys, crypto.randomUUID()])}>
        <Plus className="h-4 w-4" />{t("canvas.schemaConfig.addItem", { label: schema.title ?? t("canvas.schemaConfig.item") })}
      </Button>
    </div>
  );
}

function SchemaEditor(props: EditorProps) {
  const { t } = useTranslation();
  const { nodeId, path, schema, value, onChange } = props;
  const widget = schema["x-widget"];
  if (widget === "json") return <JsonEditor {...props} />;
  if (widget === "model") return <ModelEditor {...props} />;
  if (widget === "documents") return <DocumentAttachments key={nodeId} nodeId={nodeId} value={value} onChange={onChange} />;
  if (schema.type === "object" && schema.properties) {
    return <SchemaObjectEditor {...props} />;
  }
  if (schema.type === "object" || !schema.type) return <JsonEditor {...props} />;
  if (schema.type === "array") return <ArrayEditor {...props} />;
  if (schema.enum || schema.type === "boolean") {
    const values = schema.enum ?? [true, false];
    return <CanvasSelect id={path} label={schema.title} disabled={schema.readOnly} value={String(value ?? "")} options={values.map((entry, index) => ({ value: String(entry), label: schema["x-enum-labels"]?.[index] ?? (typeof entry === "boolean" ? entry ? t("canvas.schemaConfig.yes") : t("canvas.schemaConfig.no") : String(entry)) }))} onChange={(next) => onChange(values.find((entry) => String(entry) === next))} />;
  }
  if (widget === "textarea" || widget === "code") {
    return <CanvasTextarea id={path} aria-label={schema.title} value={String(value ?? "")} className={widget === "code" ? "font-mono" : ""} style={widget === "code" ? { minHeight: 120 } : undefined} onChange={(event) => onChange(event.target.value)} />;
  }
  if (widget === "variable") {
    return <div className="flex min-w-0 items-center gap-1"><CanvasInput id={path} aria-label={schema.title} className="min-w-0 flex-1 font-mono" value={String(value ?? "")} onChange={(event) => onChange(event.target.value)} placeholder={t("canvas.schemaConfig.variablePlaceholder")} /><VariablePicker compact nodeId={nodeId} types={schema["x-variable-types"]} label={t("canvas.schemaConfig.selectVariable", { label: schema.title ?? "" })} onSelect={onChange} /></div>;
  }
  const numeric = schema.type === "number" || schema.type === "integer";
  return <CanvasInput id={path} aria-label={schema.title} readOnly={schema.readOnly} type={numeric ? "number" : widget === "password" ? "password" : "text"} min={schema.minimum} max={schema.maximum} step={schema.type === "integer" ? 1 : "any"} value={typeof value === "number" || typeof value === "string" ? value : ""} onChange={(event) => onChange(numeric ? event.target.value === "" ? undefined : Number(event.target.value) : event.target.value)} />;
}

function isCompactField(schema: NodeConfigSchema): boolean {
  const widget = schema["x-widget"];
  if (widget === "textarea" || widget === "code" || widget === "json") return false;
  if (schema.type === "array" || schema.type === "object" || !schema.type) return false;
  return true;
}

function groupVisibleFields(schema: NodeConfigSchema, record: Record<string, unknown>): Array<Array<[string, NodeConfigSchema]>> {
  const rows: Array<Array<[string, NodeConfigSchema]>> = [];
  let compact: Array<[string, NodeConfigSchema]> = [];
  const flush = () => {
    while (compact.length) rows.push(compact.splice(0, 2));
  };
  for (const [key, child] of Object.entries(schema.properties ?? {})) {
    const condition = child["x-visible-when"];
    if (condition && record[condition.field] !== condition.value) continue;
    if (isCompactField(child)) compact.push([key, child]);
    else {
      flush();
      rows.push([[key, child]]);
    }
  }
  flush();
  return rows;
}

export function SchemaObjectEditor(props: EditorProps) {
  const { t } = useTranslation();
  const { nodeId, schema, value, path, onChange } = props;
  const record = value !== null && typeof value === "object" && !Array.isArray(value) ? value as Record<string, unknown> : {};
  return <div className="flex min-w-0 flex-col gap-3.5">
    {groupVisibleFields(schema, record).map((row) => {
      const [firstKey] = row[0];
      const pair = row.length === 2;
      const loneCompact = !pair && isCompactField(row[0][1]);
      const numericLone = loneCompact && (row[0][1].type === "number" || row[0][1].type === "integer" || row[0][1].type === "boolean");
      return (
        <div key={firstKey} className={pair ? "grid grid-cols-2 gap-3" : numericLone ? "w-1/2 pr-1.5" : "min-w-0"}>
          {row.map(([key, child]) => {
            const childPath = `${path}.${key}`;
            const widget = child["x-widget"];
            const insertVariable = widget === "textarea"
              ? <VariablePicker compact nodeId={nodeId} label={t("canvas.schemaConfig.insertVariable", { label: child.title ?? t("canvas.schemaConfig.text") })} onSelect={(reference) => onChange({ ...record, [key]: `${record[key] ?? ""}${reference}` })} />
              : undefined;
            return <CanvasField key={key} htmlFor={childPath} label={`${child.title ?? key}${schema.required?.includes(key) ? " *" : ""}`} action={insertVariable}>
              <SchemaEditor {...props} path={childPath} schema={child} value={record[key]} onChange={(next) => onChange({ ...record, [key]: next })} />
              {child.description && <p className="pt-1.5 text-xs leading-4 text-[var(--wf-muted)]">{child.description}</p>}
            </CanvasField>;
          })}
        </div>
      );
    })}
  </div>;
}

export function SchemaConfigForm({ nodeId, data, onUpdate }: { nodeId: string; data: ProfessionalNodeData; onUpdate: (patch: Record<string, unknown>) => void }) {
  const { t } = useTranslation();
  const definition = getNodeDefinition(data.kind);
  const issues = getNodeConfigIssues(data.kind, data);
  return <div className="nodrag nopan nowheel max-h-[65vh] overflow-y-auto pr-1" onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()} onKeyDown={(event) => event.stopPropagation()}>
    {definition.availability === "reserved" && <p className="mb-3 text-[11px] text-amber-200/80">
      {data.kind === "document-extractor"
        ? t("canvas.schemaConfig.reservedDocumentExtractor")
        : data.kind === "agent-v2"
        ? t("canvas.schemaConfig.reservedAgentV2")
        : t("canvas.schemaConfig.reservedExternalConnection")}
    </p>}
    <SchemaObjectEditor nodeId={nodeId} path={nodeId} schema={definition.configSchema} value={data} onChange={(next) => onUpdate(Object.fromEntries(Object.entries(next as Record<string, unknown>).filter(([key, value]) => !Object.is(value, data[key]))))} />
    {!!issues.length && <div role="status" className="mt-3 text-[11px] text-amber-200/80">{issues.map((issue) => <p key={`${issue.path}:${issue.message}`}>{issue.path}：{issue.message}</p>)}</div>}
    <NodeOutputPanel nodeId={nodeId} data={data} />
  </div>;
}
