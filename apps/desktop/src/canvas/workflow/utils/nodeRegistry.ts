import i18n from "../../../i18n";
import type {
  NodeDefinition,
  NodeOutput,
  ProfessionalNodeData,
  ProfessionalNodeKind,
  WorkflowNode,
  WorkflowNodeData,
} from "../types";
import { getNodeConfigSchemas } from "./nodeSchemas";
import { validateSchemaValue } from "./configSchema";

const OUTPUT_DECLARATION_FIELDS: Partial<Record<ProfessionalNodeKind, string>> = {
  start: "inputVariables",
  end: "outputVariables",
  code: "codeOutputVariables",
  "parameter-extractor": "extractorParams",
  "agent-v2": "agentV2Outputs",
  "human-input": "humanInputFields",
};

const registry = new Map<ProfessionalNodeKind, NodeDefinition & { storedLabel: string }>();

type Registration = Omit<NodeDefinition, "configSchema" | "label" | "category"> & {
  label: (lng?: string) => string;
  category: () => string;
};

function register({ label, category, defaultData, ...def }: Registration) {
  // Preserve the historical default for saved graphs, regardless of the UI language.
  const storedLabel = label("zh");
  registry.set(def.kind, {
    storedLabel,
    ...def,
    get label() { return label(); },
    get category() { return category(); },
    get configSchema() { return getNodeConfigSchemas()[def.kind]; },
    defaultData: () => ({ label: storedLabel, ...defaultData() }),
  });
}

register({
  kind: "start",
  label: (lng) => i18n.t("canvas.picker.professional.startTab", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "play",
  availability: "enabled",
  executor: "passthrough",
  outputs: [
    { name: "input_variables", type: "object", get description() { return i18n.t("canvas.nodeSchema.userInputVariables"); } },
  ],
  defaultData: () => ({ inputVariables: [] }),
});

register({
  kind: "end",
  label: (lng) => i18n.t("canvas.nodeSchema.end", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "stop",
  availability: "enabled",
  executor: "passthrough",
  outputs: [],
  defaultData: () => ({ outputVariables: [] }),
});

register({
  kind: "if-else",
  label: (lng) => i18n.t("canvas.picker.professional.if-else", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "code-branch",
  availability: "enabled",
  executor: "control-flow",
  outputs: [],
  defaultData: () => ({
    conditions: [
      {
        id: "if",
        logic: "and",
        items: [{ variable: "", operator: "is", value: "" }],
      },
    ],
  }),
});

register({
  kind: "iteration",
  label: (lng) => i18n.t("canvas.picker.professional.iteration", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "rotate",
  availability: "enabled",
  executor: "control-flow",
  outputs: [{ name: "output", type: "array", get description() { return i18n.t("canvas.nodeSchema.iterationOutputArray"); } }],
  defaultData: () => ({
    inputVariable: "",
    outputVariable: "",
    parallel: false,
    maxConcurrency: 1,
    errorHandling: "terminate",
    flatten: false,
  }),
});

register({
  kind: "llm",
  label: () => "LLM",
  category: () => "AI",
  icon: "wand-magic-sparkles",
  availability: "enabled",
  executor: "model",
  outputs: [
    { name: "text", type: "string", get description() { return i18n.t("canvas.nodeSchema.modelOutputText"); } },
    { name: "usage", type: "object", get description() { return i18n.t("canvas.nodeSchema.tokenUsage"); } },
  ],
  defaultData: () => ({
    llmModel: "",
    llmSystemPrompt: "你是一个有帮助的 AI 助手。请根据用户提供的上下文准确完成任务。",
    llmPrompt: "",
    llmDocuments: [],
    llmTemperature: 0.7,
    llmMaxTokens: 4096,
  }),
});

register({
  kind: "agent",
  label: () => "Agent",
  category: () => "AI",
  icon: "robot",
  availability: "enabled",
  executor: "model",
  outputs: [
    { name: "text", type: "string", get description() { return i18n.t("canvas.nodeSchema.agentOutputText"); } },
    { name: "usage", type: "object", get description() { return i18n.t("canvas.nodeSchema.tokenUsage"); } },
  ],
  defaultData: () => ({
    agentStrategy: "function-call",
    agentTools: [],
    agentSystemPrompt: "你是一个可以调用工具完成任务的 AI Agent。根据用户需求选择合适的工具，逐步完成目标。",
    agentTask: "",
  }),
});

register({
  kind: "question-classifier",
  label: (lng) => i18n.t("canvas.nodeSchema.questionClassifier", { lng }),
  category: () => "AI",
  icon: "tags",
  availability: "enabled",
  executor: "model",
  outputs: [
    { name: "class_name", type: "string", get description() { return i18n.t("canvas.nodeSchema.categoryName"); } },
    { name: "class_label", type: "string", get description() { return i18n.t("canvas.nodeSchema.categoryLabel"); } },
    { name: "usage", type: "object", get description() { return i18n.t("canvas.nodeSchema.tokenUsage"); } },
  ],
  defaultData: () => ({
    classifierModel: "",
    classifierInput: "",
    classifierClasses: [
      { name: "分类1", description: "" },
      { name: "分类2", description: "" },
    ],
    classifierInstruction: "请根据用户输入的内容，判断其属于哪个分类。",
  }),
});

register({
  kind: "parameter-extractor",
  label: (lng) => i18n.t("canvas.nodeSchema.parameterExtractor", { lng }),
  category: () => "AI",
  icon: "table-columns",
  availability: "enabled",
  executor: "model",
  outputs: [
    { name: "__is_success", type: "number", get description() { return i18n.t("canvas.nodeSchema.extractionSuccessful"); } },
    { name: "__reason", type: "string", get description() { return i18n.t("canvas.nodeSchema.failureReason"); } },
    { name: "__usage", type: "object", get description() { return i18n.t("canvas.nodeSchema.tokenUsage"); } },
  ],
  defaultData: () => ({
    extractorModel: "",
    extractorInput: "",
    extractorParams: [{ name: "", type: "string", description: "", required: true }],
    extractorInstruction: "请从用户输入中提取指定的参数值，以 JSON 格式返回。",
    reasoningMode: false,
  }),
});

register({
  kind: "embeddings",
  label: (lng) => i18n.t("canvas.picker.professional.embeddings", { lng }),
  category: () => "AI",
  icon: "layer-group",
  availability: "enabled",
  executor: "embedding",
  outputs: [
    { name: "count", type: "number", get description() { return i18n.t("canvas.nodeSchema.inputTextCount"); } },
    { name: "dimensions", type: "number", get description() { return i18n.t("canvas.nodeSchema.vectorDimensions"); } },
    { name: "providerId", type: "string", get description() { return i18n.t("canvas.nodeSchema.actualProviderId"); } },
    { name: "modelId", type: "string", get description() { return i18n.t("canvas.nodeSchema.actualModelId"); } },
  ],
  defaultData: () => ({
    embeddingModel: "",
    texts: [""],
  }),
});

register({
  kind: "knowledge-retrieval",
  label: (lng) => i18n.t("canvas.picker.professional.knowledge-retrieval", { lng }),
  category: () => i18n.t("canvas.nodeSchema.knowledge"),
  icon: "book",
  availability: "enabled",
  executor: "retrieval",
  outputs: [
    { name: "documents", type: "array", get description() { return i18n.t("canvas.nodeSchema.retrievedDocuments"); } },
    { name: "content", type: "string", get description() { return i18n.t("canvas.nodeSchema.combinedText"); } },
    { name: "scope", type: "string", get description() { return i18n.t("canvas.nodeSchema.effectiveKnowledgeScope"); } },
    { name: "revision", type: "string", get description() { return i18n.t("canvas.nodeSchema.revision"); } },
  ],
  defaultData: () => ({
    knowledgeBaseId: "project",
    knowledgeTopK: 3,
    queryVariable: "",
    retrievalMode: "semantic",
    scoreThreshold: 0.5,
    rerankModel: "",
  }),
});

register({
  kind: "code",
  label: (lng) => i18n.t("canvas.picker.professional.code", { lng }),
  category: () => i18n.t("canvas.nodeSchema.data"),
  icon: "code",
  availability: "enabled",
  executor: "code",
  outputs: [],
  defaultData: () => ({
    codeLanguage: "javascript",
    codeScript: "",
    codeInputVariables: [],
    codeOutputVariables: [],
  }),
});

register({
  kind: "http-request",
  label: (lng) => i18n.t("canvas.picker.professional.http-request", { lng }),
  category: () => i18n.t("canvas.nodeSchema.data"),
  icon: "globe",
  availability: "enabled",
  executor: "http",
  outputs: [
    { name: "body", type: "string", get description() { return i18n.t("canvas.nodeSchema.responseBody"); } },
    { name: "status_code", type: "number", get description() { return i18n.t("canvas.nodeSchema.httpStatusCode"); } },
    { name: "headers", type: "object", get description() { return i18n.t("canvas.nodeSchema.responseHeaders"); } },
  ],
  defaultData: () => ({
    httpMethod: "GET",
    httpUrl: "",
    httpHeaders: {},
    httpBody: "",
    httpTimeout: 30,
    httpRetryCount: 0,
  }),
});

register({
  kind: "template-transform",
  label: (lng) => i18n.t("canvas.picker.professional.template-transform", { lng }),
  category: () => i18n.t("canvas.nodeSchema.data"),
  icon: "file-code",
  availability: "enabled",
  executor: "transform",
  outputs: [{ name: "output", type: "string", get description() { return i18n.t("canvas.nodeSchema.renderedText"); } }],
  defaultData: () => ({
    templateInputVariables: [],
    templateScript: "",
  }),
});

register({
  kind: "variable-aggregator",
  label: (lng) => i18n.t("canvas.nodeSchema.variableAggregator", { lng }),
  category: () => i18n.t("canvas.nodeSchema.data"),
  icon: "layer-group",
  availability: "enabled",
  executor: "transform",
  outputs: [{ name: "output", type: "string", get description() { return i18n.t("canvas.nodeSchema.aggregatedResult"); } }],
  defaultData: () => ({
    aggregatorOutputType: "string",
    aggregatorVariables: [],
  }),
});

register({
  kind: "tool",
  label: (lng) => i18n.t("canvas.nodeSchema.toolCall", { lng }),
  category: () => i18n.t("canvas.picker.professional.tools"),
  icon: "wrench",
  availability: "reserved",
  executor: "http",
  outputs: [
    { name: "text", type: "string", get description() { return i18n.t("canvas.nodeSchema.toolOutputText"); } },
    { name: "json", type: "object", get description() { return i18n.t("canvas.nodeSchema.toolOutputJson"); } },
  ],
  defaultData: () => ({ toolId: "", toolParams: {} }),
});

register({
  kind: "human-input",
  label: (lng) => i18n.t("canvas.nodeSchema.humanApproval", { lng }),
  category: () => i18n.t("canvas.picker.professional.tools"),
  icon: "user-check",
  availability: "enabled",
  executor: "human",
  outputs: [
    { name: "action", type: "string", get description() { return i18n.t("canvas.nodeSchema.userActionResult"); } },
  ],
  defaultData: () => ({
    humanInputFields: [{ name: "", type: "string", label: "", required: true }],
    humanInputPrompt: "",
  }),
});

register({
  kind: "answer",
  label: (lng) => i18n.t("canvas.nodeSchema.directAnswer", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "message-square",
  availability: "enabled",
  executor: "passthrough",
  outputs: [{ name: "answer", type: "string", get description() { return i18n.t("canvas.nodeSchema.answerContent"); } }],
  defaultData: () => ({
    answerTemplate: "",
    answerVariables: [],
  }),
});

register({
  kind: "iteration-start",
  label: (lng) => i18n.t("canvas.nodeSchema.iterationStart", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "log-in",
  availability: "enabled",
  executor: "control-flow",
  outputs: [{ name: "item", type: "object", get description() { return i18n.t("canvas.nodeSchema.currentIterationItem"); } }],
  defaultData: () => ({}),
});

register({
  kind: "loop",
  label: (lng) => i18n.t("canvas.picker.professional.loop", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "repeat",
  availability: "enabled",
  executor: "control-flow",
  outputs: [{ name: "output", type: "object", get description() { return i18n.t("canvas.nodeSchema.finalLoopOutput"); } }],
  defaultData: () => ({
    loopVariable: "",
    loopCondition: "",
    loopMaxIterations: 100,
    errorHandling: "terminate",
  }),
});

register({
  kind: "loop-start",
  label: (lng) => i18n.t("canvas.nodeSchema.loopStart", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "log-in",
  availability: "enabled",
  executor: "control-flow",
  outputs: [{ name: "context", type: "object", get description() { return i18n.t("canvas.nodeSchema.loopContext"); } }],
  defaultData: () => ({}),
});

register({
  kind: "loop-end",
  label: (lng) => i18n.t("canvas.nodeSchema.loopEnd", { lng }),
  category: () => i18n.t("canvas.nodeSchema.flowControl"),
  icon: "log-out",
  availability: "enabled",
  executor: "control-flow",
  outputs: [],
  defaultData: () => ({}),
});

register({
  kind: "agent-v2",
  label: () => "Agent V2",
  category: () => "AI",
  icon: "bot",
  // The runtime currently has only the Canvas one-shot completion seam. Keep
  // this node visible for existing graphs, but do not advertise the promised
  // tool/approval/cancellation/memory/structured-output Agent V2 semantics.
  availability: "reserved",
  executor: "model",
  outputs: [
    { name: "text", type: "string", get description() { return i18n.t("canvas.nodeSchema.agentOutputText"); } },
    { name: "usage", type: "object", get description() { return i18n.t("canvas.nodeSchema.tokenUsage"); } },
  ],
  defaultData: () => ({
    agentV2Model: "",
    agentV2Task: "",
    agentV2SystemPrompt: "你是一个自主 Agent，可以使用可用工具来完成用户指定的任务。",
    agentV2Tools: [],
    agentV2Outputs: [],
    agentV2Memory: false,
  }),
});

register({
  kind: "document-extractor",
  label: (lng) => i18n.t("canvas.nodeSchema.documentExtraction", { lng }),
  category: () => i18n.t("canvas.nodeSchema.knowledge"),
  icon: "file-text",
  availability: "reserved",
  executor: "retrieval",
  outputs: [
    { name: "text", type: "string", get description() { return i18n.t("canvas.nodeSchema.extractedText"); } },
  ],
  defaultData: () => ({
    docExtractorFileVariable: "",
    docExtractorIsArray: false,
  }),
});

register({
  kind: "variable-assigner",
  label: (lng) => i18n.t("canvas.picker.professional.variable-assigner", { lng }),
  category: () => i18n.t("canvas.nodeSchema.data"),
  icon: "equal",
  availability: "enabled",
  executor: "transform",
  outputs: [],
  defaultData: () => ({
    assignerTarget: "",
    assignerMode: "set",
    assignerValue: "",
  }),
});

register({
  kind: "list-operator",
  label: (lng) => i18n.t("canvas.picker.professional.list-operator", { lng }),
  category: () => i18n.t("canvas.nodeSchema.data"),
  icon: "list",
  availability: "enabled",
  executor: "transform",
  outputs: [
    { name: "result", type: "array", get description() { return i18n.t("canvas.nodeSchema.processedList"); } },
    { name: "first", type: "object", get description() { return i18n.t("canvas.nodeSchema.firstItem"); } },
    { name: "last", type: "object", get description() { return i18n.t("canvas.nodeSchema.lastItem"); } },
  ],
  defaultData: () => ({
    listOperatorInput: "",
    listOperatorAction: "filter",
    listOperatorCondition: "",
    listOperatorExtractField: "",
    listOperatorOrderBy: "",
    listOperatorLimit: 0,
  }),
});

register({
  kind: "trigger-schedule",
  label: (lng) => i18n.t("canvas.nodeSchema.scheduledTrigger", { lng }),
  category: () => i18n.t("canvas.nodeSchema.triggers"),
  icon: "clock",
  availability: "reserved",
  executor: "passthrough",
  outputs: [
    { name: "trigger_time", type: "string", get description() { return i18n.t("canvas.nodeSchema.isoTime"); } },
    { name: "context", type: "object", get description() { return i18n.t("canvas.nodeSchema.triggerContext"); } },
  ],
  defaultData: () => ({
    scheduleFrequency: "daily",
    scheduleTime: "09:00",
    scheduleTimezone: "Asia/Shanghai",
    scheduleCron: "",
    scheduleDayOfWeek: [],
  }),
});

register({
  kind: "trigger-webhook",
  label: () => "Webhook",
  category: () => i18n.t("canvas.nodeSchema.triggers"),
  icon: "webhook",
  availability: "reserved",
  executor: "http",
  outputs: [
    { name: "body", type: "object", get description() { return i18n.t("canvas.nodeSchema.webhookBody"); } },
    { name: "headers", type: "object", get description() { return i18n.t("canvas.nodeSchema.requestHeaders"); } },
    { name: "query", type: "object", get description() { return i18n.t("canvas.nodeSchema.queryParameters"); } },
  ],
  defaultData: () => ({
    webhookMethod: "POST",
    webhookPath: "",
    webhookHeaders: {},
    webhookAuthType: "none",
    webhookAuthSecret: "",
    webhookAsync: false,
  }),
});

register({
  kind: "trigger-plugin",
  label: (lng) => i18n.t("canvas.nodeSchema.pluginTrigger", { lng }),
  category: () => i18n.t("canvas.nodeSchema.triggers"),
  icon: "puzzle",
  availability: "reserved",
  executor: "passthrough",
  outputs: [
    { name: "event_data", type: "object", get description() { return i18n.t("canvas.nodeSchema.pluginEventData"); } },
  ],
  defaultData: () => ({
    pluginProvider: "",
    pluginEvent: "",
    pluginParams: {},
    pluginCredentialId: "",
  }),
});

register({
  kind: "datasource",
  label: (lng) => i18n.t("canvas.nodeSchema.dataSource", { lng }),
  category: () => i18n.t("canvas.nodeSchema.data"),
  icon: "cylinder",
  availability: "reserved",
  executor: "retrieval",
  outputs: [
    { name: "data", type: "object", get description() { return i18n.t("canvas.nodeSchema.dataReturnedByTheSource"); } },
    { name: "files", type: "array", get description() { return i18n.t("canvas.nodeSchema.associatedFiles"); } },
  ],
  defaultData: () => ({
    datasourceType: "api",
    datasourcePlugin: "",
    datasourceParams: {},
    datasourceCredentialId: "",
    datasourceExtensions: [],
  }),
});

register({
  kind: "knowledge-index",
  label: (lng) => i18n.t("canvas.nodeSchema.knowledgeIndex", { lng }),
  category: () => i18n.t("canvas.nodeSchema.knowledge"),
  icon: "database",
  availability: "reserved",
  executor: "transform",
  outputs: [
    { name: "index_id", type: "string", get description() { return i18n.t("canvas.nodeSchema.indexId"); } },
    { name: "chunk_count", type: "number", get description() { return i18n.t("canvas.nodeSchema.chunkCount"); } },
  ],
  defaultData: () => ({
    indexSourceVariable: "",
    indexChunkSize: 500,
    indexChunkOverlap: 50,
    indexEmbeddingModel: "",
    indexRetrievalMode: "semantic",
    indexKeywords: 0,
  }),
});

export function getNodeDefinition(kind: ProfessionalNodeKind): NodeDefinition {
  const def = registry.get(kind);
  if (!def) throw new Error(`Unknown professional node kind: ${kind}`);
  return def;
}

export function createDefaultNodeData(kind: ProfessionalNodeKind): ProfessionalNodeData {
  const definition = getNodeDefinition(kind);
  return { ...definition.defaultData(), kind, status: "idle" } as ProfessionalNodeData;
}

export function nodeDisplayLabel(data: WorkflowNodeData): string {
  const definition = registry.get(data.kind as ProfessionalNodeKind);
  if (definition && data.label === definition.storedLabel) return definition.label;
  return data.label ?? i18n.t("canvas.nodeSchema.node");
}

export function normalizeProfessionalData(data: WorkflowNodeData, nodeType?: string): WorkflowNodeData {
  const kind = data.kind ?? (nodeType?.startsWith("professional-") ? nodeType.slice(13) : undefined);
  if (!registry.has(kind as ProfessionalNodeKind)) return data;
  const defaults = createDefaultNodeData(kind as ProfessionalNodeKind);
  // Migration is intentionally distinct from creation: old missing selectors
  // meant both vaults, whereas new nodes start with least-scope project only.
  if (kind === "knowledge-retrieval" && !Object.prototype.hasOwnProperty.call(data, "knowledgeBaseId")) {
    defaults.knowledgeBaseId = "mixed";
  }
  return { ...defaults, ...data, kind, status: data.status ?? defaults.status } as ProfessionalNodeData;
}

export function normalizeProfessionalNode(node: WorkflowNode): WorkflowNode {
  return { ...node, data: normalizeProfessionalData(node.data, node.type) };
}

export function getNodeOutputs(kind: ProfessionalNodeKind, data: Record<string, unknown> = {}): NodeOutput[] {
  const declared = (key: string): NodeOutput[] => {
    const entries = data[key];
    if (!Array.isArray(entries)) return [];
    return entries.flatMap((entry) =>
      entry && typeof entry.name === "string" && entry.name.trim()
        ? [{ name: entry.name, type: typeof entry.type === "string" ? entry.type : "string", description: typeof entry.description === "string" ? entry.description : undefined }]
        : [],
    );
  };
  if (kind === "variable-aggregator") {
    return [{ name: "output", type: String(data.aggregatorOutputType ?? "string"),
      description: data.aggregatorOutputType === "array" ? i18n.t("canvas.nodeSchema.collected") : i18n.t("canvas.nodeSchema.firstBranch"),
    }];
  }
  if (kind === "variable-assigner") {
    return [{ name: "output", type: "object", get description() { return i18n.t("canvas.nodeSchema.assignedVariables"); } }];
  }
  const outputs = kind === "start" ? [] : getNodeDefinition(kind).outputs;
  const field = OUTPUT_DECLARATION_FIELDS[kind];
  const combined = [...outputs, ...(field ? declared(field) : [])];
  const names = new Set<string>();
  return combined.filter((output) => names.has(output.name) ? false : (names.add(output.name), true));
}

export function getNodeConfigIssues(kind: ProfessionalNodeKind, data: Record<string, unknown>) {
  const definition = getNodeDefinition(kind);
  const issues = validateSchemaValue(definition.configSchema, data);
  const field = OUTPUT_DECLARATION_FIELDS[kind];
  const declarations = field ? data[field] : undefined;
  const reserved = new Set(kind === "start" ? [] : definition.outputs.map((output) => output.name));
  if (Array.isArray(declarations)) {
    declarations.forEach((entry, index) => {
      if (entry && reserved.has(entry.name)) issues.push({ path: `${field}.${index}.name`, message: i18n.t("canvas.nodeSchema.conflict", { name: entry.name }) });
    });
  }
  return issues;
}

export function getAllNodeDefinitions(): NodeDefinition[] {
  return Array.from(registry.values());
}
