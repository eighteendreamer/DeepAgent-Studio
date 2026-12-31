import { useTranslation } from "react-i18next";
import type { ProfessionalNodeData } from "../../types";
import { getNodeDefinition, getNodeOutputs } from "../../utils/nodeRegistry";
import { NodeTextOutput } from "../../components/NodeTextOutput";
import { nodeResultText } from "../../utils/nodeOutput";

// Use the same localized enum labels on the card and in the settings panel.
function optionLabel(kind: ProfessionalNodeData["kind"], field: string, value: unknown) {
  const definition = getNodeDefinition(kind);
  const schema = definition.configSchema.properties?.[field];
  const index = schema?.enum?.findIndex(entry => entry === value) ?? -1;
  return schema?.["x-enum-labels"]?.[index] ?? definition.label;
}

interface Props {
  data: ProfessionalNodeData;
}

export function StartContent({ data }: Props) {
  const { t } = useTranslation();
  const vars = data.inputVariables ?? [];
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-xs text-[var(--wf-muted)]">
        {vars.length > 0 ? t("canvas.nodeSchema.inputVariables") + " · " + vars.length : t("canvas.nodeSummary.defineInputs")}
      </span>
      {vars.length > 0 && (
        <div className="flex flex-wrap gap-1">
          {vars.slice(0, 4).map((v) => (
            <span key={v.name} className="rounded px-1 py-0.5 text-[9px]" style={{ background: "rgba(59,130,246,0.15)", color: "rgba(59,130,246,0.8)" }}>
              {v.name}
            </span>
          ))}
          {vars.length > 4 && (
            <span className="text-[9px]" style={{ color: "rgba(248,248,248,0.3)" }}>+{vars.length - 4}</span>
          )}
        </div>
      )}
    </div>
  );
}

export function EndContent({ data }: Props) {
  const { t } = useTranslation();
  const count = getNodeOutputs("end", data).length;
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {count > 0 ? t("canvas.nodeOutput.variables") + " · " + count : t("canvas.nodeSummary.defineOutputs")}
    </span>
  );
}

export function IfElseContent({ data }: Props) {
  const { t } = useTranslation();
  const conds = data.conditions ?? [];
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {conds.length > 0 ? t("canvas.nodeSchema.conditions") + " · " + conds.length : t("canvas.nodeSummary.branchConditions")}
    </span>
  );
}

export function IterationContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSummary.iterate")}
    </span>
  );
}

export function LLMContent({ data }: Props) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-1.5">
        <span className="max-w-[75%] truncate rounded-full bg-[var(--wf-accent-soft)] px-2.5 py-1 text-xs font-medium text-[var(--wf-accent-text)]">
          {data.llmModel || t("canvas.nodeSummary.autoModel")}
        </span>
        {data.llmTemperature != null && (
          <span className="text-xs text-[var(--wf-muted)]">
            T={data.llmTemperature}
          </span>
        )}
      </div>
      <NodeTextOutput output={nodeResultText(data.result)} status={data.status} />
    </div>
  );
}

export function AgentContent({ data }: Props) {
  const { t } = useTranslation();
  return (
    <div className="flex items-center gap-1.5">
      <span className="max-w-[75%] truncate rounded-full bg-[var(--wf-accent-soft)] px-2.5 py-1 text-xs font-medium text-[var(--wf-accent-text)]">
        {data.agentStrategy === "react" ? "ReAct" : t("canvas.nodeSchema.functionCalling")}
      </span>
      {(data.agentTools?.length ?? 0) > 0 && (
        <span className="text-xs text-[var(--wf-muted)]">
          {t("canvas.picker.professional.tools")} · {data.agentTools!.length}
        </span>
      )}
    </div>
  );
}

export function QuestionClassifierContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSummary.route")}
    </span>
  );
}

export function ParameterExtractorContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSummary.extract")}
    </span>
  );
}

export function KnowledgeRetrievalContent({ data }: Props) {
  const { t } = useTranslation();
  return (
    <div className="flex items-center gap-1.5">
      <span className="rounded px-1 py-0.5 text-[9px] font-medium" style={{ background: "rgba(6,182,212,0.2)", color: "rgba(6,182,212,0.9)" }}>
        RAG
      </span>
      {data.knowledgeTopK && (
        <span className="text-xs text-[var(--wf-muted)]">
          {t("canvas.nodeSchema.resultsToRetrieve")} · {data.knowledgeTopK}
        </span>
      )}
    </div>
  );
}

export function CodeContent({ data }: Props) {
  const lang = data.codeLanguage ?? "javascript";
  return (
    <div className="flex flex-col gap-1.5">
      <span className="rounded px-1 py-0.5 text-[9px] font-medium self-start" style={{ background: "rgba(16,185,129,0.2)", color: "rgba(16,185,129,0.9)" }}>
        {lang === "python" ? "Python" : "JavaScript"}
      </span>
      {data.codeScript && (
        <div className="text-[10px] font-mono truncate" style={{ color: "rgba(248,248,248,0.5)" }}>
          {data.codeScript.split("\n")[0]}
        </div>
      )}
    </div>
  );
}

export function HttpRequestContent({ data }: Props) {
  const method = data.httpMethod ?? "GET";
  const colors: Record<string, string> = { GET: "#22c55e", POST: "#3b82f6", PUT: "#f59e0b", DELETE: "#ef4444" };
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center gap-1.5">
        <span className="rounded px-1 py-0.5 text-[9px] font-bold" style={{ background: `${colors[method]}22`, color: colors[method] }}>
          {method}
        </span>
      </div>
      {data.httpUrl && (
        <div className="text-[10px] truncate" style={{ color: "rgba(248,248,248,0.5)" }}>
          {data.httpUrl}
        </div>
      )}
    </div>
  );
}

export function TemplateTransformContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSummary.render")}
    </span>
  );
}

export function VariableAggregatorContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSummary.merge")}
    </span>
  );
}

export function ToolContent({ data }: Props) {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {data.toolId ? t("canvas.nodeSchema.toolId") + " · " + data.toolId : t("canvas.nodeSummary.chooseTool")}
    </span>
  );
}

export function HumanInputContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSummary.approval")}
    </span>
  );
}

export function AnswerContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSummary.reply")}
    </span>
  );
}

export function LoopContent({ data }: Props) {
  const { t } = useTranslation();
  const max = data.loopMaxIterations;
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {max ? t("canvas.nodeSchema.maximumIterations") + " · " + max : t("canvas.nodeSummary.loopCondition")}
    </span>
  );
}

export function IterationStartContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSchema.currentIterationItem")}
    </span>
  );
}

export function LoopStartContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSchema.loopStart")}
    </span>
  );
}

export function LoopEndContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSchema.loopEnd")}
    </span>
  );
}

export function AgentV2Content({ data }: Props) {
  const { t } = useTranslation();
  const outputs = (data.agentV2Outputs ?? []) as Array<{ name: string }>;
  return (
    <div className="flex items-center gap-1.5">
      <span className="max-w-[75%] truncate rounded-full bg-[var(--wf-accent-soft)] px-2.5 py-1 text-xs font-medium text-[var(--wf-accent-text)]">
        V2
      </span>
      {outputs.length > 0 && (
        <span className="text-xs text-[var(--wf-muted)]">
          {t("canvas.nodeOutput.variables")} · {outputs.length}
        </span>
      )}
    </div>
  );
}

export function DocumentExtractorContent() {
  const { t } = useTranslation();
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {t("canvas.nodeSummary.extractText")}
    </span>
  );
}

export function VariableAssignerContent({ data }: Props) {
  const { t } = useTranslation();
  const target = data.assignerTarget;
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {target ? `${target} = ...` : t("canvas.nodeSummary.assign")}
    </span>
  );
}

export function ListOperatorContent({ data }: Props) {
  useTranslation();
  const label = optionLabel("list-operator", "listOperatorAction", data.listOperatorAction ?? "filter");
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {label}
    </span>
  );
}

export function TriggerScheduleContent({ data }: Props) {
  useTranslation();
  const label = optionLabel("trigger-schedule", "scheduleFrequency", data.scheduleFrequency ?? "daily");
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {label}
    </span>
  );
}

export function TriggerWebhookContent({ data }: Props) {
  const method = (data.webhookMethod as string) ?? "POST";
  const colors: Record<string, string> = { GET: "#22c55e", POST: "#3b82f6", PUT: "#f59e0b" };
  return (
    <div className="flex items-center gap-1.5">
      <span className="rounded px-1 py-0.5 text-[9px] font-bold" style={{ background: `${colors[method]}22`, color: colors[method] }}>
        {method}
      </span>
      {(data.webhookPath as string) && (
        <span className="text-[10px] truncate" style={{ color: "rgba(248,248,248,0.5)" }}>
          {data.webhookPath as string}
        </span>
      )}
    </div>
  );
}

export function TriggerPluginContent({ data }: Props) {
  const { t } = useTranslation();
  const provider = data.pluginProvider;
  return (
    <span className="text-xs text-[var(--wf-muted)]">
      {provider ? t("canvas.nodeSchema.plugins") + " · " + provider : t("canvas.nodeSummary.choosePlugin")}
    </span>
  );
}

export function DatasourceContent({ data }: Props) {
  useTranslation();
  const label = optionLabel("datasource", "datasourceType", data.datasourceType ?? "api");
  return (
    <div className="flex items-center gap-1.5">
      <span className="rounded px-1 py-0.5 text-[9px] font-medium" style={{ background: "rgba(16,185,129,0.2)", color: "rgba(16,185,129,0.9)" }}>
        {label}
      </span>
      {(data.datasourcePlugin as string) && (
        <span className="text-[9px] truncate" style={{ color: "rgba(248,248,248,0.4)" }}>
          {data.datasourcePlugin as string}
        </span>
      )}
    </div>
  );
}

export function KnowledgeIndexContent({ data }: Props) {
  const { t } = useTranslation();
  const label = optionLabel("knowledge-index", "indexRetrievalMode", data.indexRetrievalMode ?? "semantic");
  return (
    <div className="flex items-center gap-1.5">
      <span className="rounded px-1 py-0.5 text-[9px] font-medium" style={{ background: "rgba(6,182,212,0.2)", color: "rgba(6,182,212,0.9)" }}>
        {t("canvas.nodeSummary.index")}
      </span>
      <span className="text-xs text-[var(--wf-muted)]">
        {label} · {t("canvas.nodeSchema.chunkSize")} {(data.indexChunkSize as number) ?? 500}
      </span>
    </div>
  );
}
