import type { Node, Edge } from "@xyflow/react";
import type { ModelScenario } from "./store/canvasSettingsStore";

export type CanvasMode = "creative" | "professional";
export type NodeStatus = "idle" | "running" | "completed" | "error";

export type NodeAlignMode = "left" | "center-x" | "right" | "top" | "center-y" | "bottom";

export type CreativeNodeKind =
  | "category-picker"
  | "text-gen"
  | "image-input"
  | "image-gen"
  | "image-compare"
  | "image-edit"
  | "script-gen"
  | "video-gen"
  | "video-edit"
  | "video-stitch"
  | "camera"
  | "lens"
  | "focal-length"
  | "aperture"
  | "director"
  | "creative-template"
  | "character-face"
  | "character-body"
  | "character-style"
  | "audio"
  | "storyboard-grid";

export type ProfessionalNodeKind =
  | "start"
  | "end"
  | "answer"
  | "if-else"
  | "iteration"
  | "iteration-start"
  | "loop"
  | "loop-start"
  | "loop-end"
  | "llm"
  | "agent"
  | "agent-v2"
  | "question-classifier"
  | "parameter-extractor"
  | "embeddings"
  | "knowledge-retrieval"
  | "knowledge-index"
  | "document-extractor"
  | "datasource"
  | "code"
  | "http-request"
  | "template-transform"
  | "variable-aggregator"
  | "variable-assigner"
  | "list-operator"
  | "trigger-schedule"
  | "trigger-webhook"
  | "trigger-plugin"
  | "tool"
  | "human-input";

export type WorkflowNodeKind = CreativeNodeKind | ProfessionalNodeKind;

export interface NodeOutput {
  name: string;
  type: string;
  description?: string;
}

export type ExecutorKind = "passthrough" | "model" | "embedding" | "code" | "http" | "retrieval" | "control-flow" | "transform" | "human";

export interface NodeConfigSchema {
  type?: "string" | "number" | "integer" | "boolean" | "object" | "array";
  title?: string;
  description?: string;
  default?: unknown;
  enum?: Array<string | number | boolean>;
  properties?: Record<string, NodeConfigSchema>;
  items?: NodeConfigSchema;
  required?: string[];
  minimum?: number;
  maximum?: number;
  minLength?: number;
  minItems?: number;
  maxItems?: number;
  pattern?: string;
  format?: string;
  additionalProperties?: boolean | NodeConfigSchema;
  "x-widget"?: "textarea" | "code" | "variable" | "model" | "tool" | "json" | "password" | "documents";
  /** Model capability used by the model picker (defaults to text for legacy schemas). */
  "x-model-scenario"?: ModelScenario;
  "x-enum-labels"?: string[];
  "x-variable-types"?: string[];
  "x-visible-when"?: { field: string; value: unknown };
  readOnly?: boolean;
}

export interface NodeDefinition {
  kind: ProfessionalNodeKind;
  label: string;
  category: string;
  icon: string;
  availability: "enabled" | "reserved";
  executor: ExecutorKind;
  outputs: NodeOutput[];
  configSchema: NodeConfigSchema;
  defaultData: () => Record<string, unknown>;
}

export interface CreativeNodeData {
  label: string;
  kind: CreativeNodeKind;
  status: NodeStatus;
  errorMessage?: string;
  prompt?: string;
  model?: string;
  output?: string;
  imageModel?: string;
  imagePrompt?: string;
  imageUrl?: string;
  imageInputUrls?: string[];
  /** 内核提示词档案引用；系统提示词正文只留在后端档案里。 */
  promptProfileId?: string;
  promptProfileVersion?: number;
  aspectRatio?: string;
  resolution?: string;
  /** 内核真正读取的输出尺寸（"WxH" 或 "auto"），由比例与分辨率折算而来。 */
  size?: string;
  batchCount?: number;
  gptImage2Quality?: "low" | "medium" | "high" | "auto";
  customSize?: string;
  _storyboardLabel?: string;
  _storyboardKey?: string;
  _creativeLabel?: string;
  /** 一级模板和二级动作，用于在节点上保留用户选择的语义。 */
  creativeCategory?: string;
  creativeCategoryKey?: string;
  creativeAction?: string;
  creativeActionKey?: string;
  /** @deprecated 旧版供应商分段字段，仅用于兼容历史画布；新逻辑统一使用 videoModel。 */
  videoService?: string;
  videoModel?: string;
  videoPrompt?: string;
  videoInputUrl?: string;
  videoUrl?: string;
  /** Stable local editing project and its last exported artifact. */
  videoEditProjectId?: string;
  videoEditInputRefs?: string[];
  videoEditOutputRef?: string;
  videoEditStatus?: "empty" | "ready" | "dirty" | "exported";
  videoEditInputFingerprint?: string;
  videoEditTrimStart?: number;
  videoEditTrimEnd?: number;
  videoDuration?: number;
  videoProgress?: number;
  videoTaskId?: string;
  /** Backend-generated input/provider binding paired with videoTaskId for safe resume. */
  videoTaskFingerprint?: string;
  /** 音频节点：方向由用户显式选择，内核不猜。 */
  audioOperation?: "speech_transcribe" | "speech_synthesize";
  audioModel?: string;
  /** 待转写音频的 artifact 引用。 */
  audioReference?: string;
  /** 供应商音色 id；留空则由供应商给出自己的报错。 */
  audioVoice?: string;
  audioFormat?: string;
  audioUrl?: string;
  /** 仅用于界面展示的原文件名。 */
  audioReferenceName?: string;
  leftImageUrl?: string;
  rightImageUrl?: string;
  editMode?: "crop" | "remove-bg" | "upscale" | "repaint";
  inputVideoUrls?: string[];
  result?: unknown;
  executionTime?: number;
  [key: string]: unknown;
}

export interface InputVariableDefinition {
  name: string;
  type: string;
  required?: boolean;
  description?: string;
  default?: unknown;
  options?: string[];
  minLength?: number;
  maxLength?: number;
  minimum?: number;
  maximum?: number;
}

export interface ProfessionalNodeData {
  label: string;
  description?: string;
  kind: ProfessionalNodeKind;
  status: NodeStatus;
  errorMessage?: string;
  inputVariables?: InputVariableDefinition[];
  outputMapping?: Record<string, string>;
  conditions?: Array<{
    id: string;
    logic: "and" | "or";
    items: Array<{ variable: string; operator: string; value: string }>;
  }>;
  llmModel?: string;
  llmPrompt?: string;
  llmSystemPrompt?: string;
  llmTemperature?: number;
  llmMaxTokens?: number;
  embeddingModel?: string;
  texts?: string[];
  text?: string;
  agentTools?: string[];
  agentStrategy?: "function-call" | "react";
  codeLanguage?: "javascript" | "python";
  codeScript?: string;
  httpMethod?: "GET" | "POST" | "PUT" | "DELETE";
  httpUrl?: string;
  httpHeaders?: Record<string, string>;
  httpBody?: string;
  knowledgeBaseId?: string;
  knowledgeTopK?: number;
  toolId?: string;
  toolParams?: Record<string, unknown>;
  result?: unknown;
  executionTime?: number;
  [key: string]: unknown;
}

export type WorkflowNodeData = CreativeNodeData | ProfessionalNodeData;

export type WorkflowNode = Node<WorkflowNodeData, string>;
export type WorkflowEdge = Edge<{ dataType?: string }>;

export interface NodePickerPosition {
  x: number;
  y: number;
  worldX: number;
  worldY: number;
}

export interface CreativeNodeCategory {
  group: string;
  items: Array<{ kind: CreativeNodeKind; label: string; icon: string }>;
}

export interface CreativePickerOption {
  key: string;
  labelKey?: string;
  kind: CreativeNodeKind;
  icon?: string;
  description?: string;
}

export interface CreativePickerCategory {
  key: string;
  icon: string;
  options?: CreativePickerOption[];
  optionGroups?: Array<{ key: string; options: CreativePickerOption[] }>;
  action?: "create" | "upload";
  directKind?: CreativeNodeKind;
}

export interface ProfessionalNodeCategory {
  group: string;
  color: string;
  items: Array<{ kind: ProfessionalNodeKind; label: string; icon: string }>;
}

export const CREATIVE_NODE_CATEGORIES: CreativeNodeCategory[] = [
  {
    group: "图文创作",
    items: [
      { kind: "text-gen", label: "文本生成", icon: "pen" },
      { kind: "image-gen", label: "图片生成", icon: "image" },
      { kind: "image-compare", label: "图片对比", icon: "left-right" },
      { kind: "image-edit", label: "图片编辑", icon: "wand-magic-sparkles" },
    ],
  },
  {
    group: "视频创作",
    items: [
      { kind: "script-gen", label: "脚本生成", icon: "file-lines" },
      { kind: "video-gen", label: "视频生成", icon: "video" },
      { kind: "video-edit", label: "视频编辑", icon: "film" },
      { kind: "video-stitch", label: "视频拼接", icon: "film" },
    ],
  },
];

/**
 * 画布双击后的产品入口。它和 CREATIVE_NODE_CATEGORIES 分开，避免把
 * “用户意图菜单”误当成执行器节点注册表；后者仍用于 React Flow 的节点类型。
 */
export const CREATIVE_NODE_PICKER_CATEGORIES: CreativePickerCategory[] = [
  {
    key: "text",
    icon: "pen",
    options: [
      { key: "write", kind: "text-gen", icon: "pen" },
      { key: "parse-document", kind: "text-gen", icon: "file-lines" },
      { key: "text-to-image", kind: "image-gen", icon: "image" },
      { key: "text-to-video", kind: "video-gen", icon: "video" },
      { key: "image-to-prompt", kind: "text-gen", icon: "wand-magic-sparkles" },
    ],
  },
  {
    key: "image",
    icon: "image",
    options: [
      { key: "upload-image", kind: "image-gen", icon: "upload" },
      { key: "image-to-image", kind: "image-gen", icon: "wand-magic-sparkles" },
      { key: "image-to-video", kind: "video-gen", icon: "video" },
      { key: "replace-background", kind: "image-edit", icon: "crop" },
      { key: "first-frame-to-video", kind: "video-gen", icon: "film" },
    ],
  },
  {
    key: "video",
    icon: "video",
    options: [
      { key: "text-to-video", kind: "video-gen", icon: "video" },
      { key: "image-to-video", labelKey: "canvas.picker.options.single-image-to-video", kind: "video-gen", icon: "image" },
    ],
  },
  {
    key: "camera",
    icon: "bullseye",
    options: [
      { key: "camera", labelKey: "canvas.picker.categories.camera", kind: "camera", icon: "bullseye" },
      { key: "lens", kind: "lens", icon: "magnifying-glass" },
      { key: "focal-length", kind: "focal-length", icon: "left-right" },
      { key: "aperture", kind: "aperture", icon: "circle-notch" },
    ],
  },
  {
    key: "director",
    icon: "circle-user",
    directKind: "director",
  },
  {
    key: "compare",
    icon: "left-right",
    directKind: "image-compare",
  },
  {
    key: "template",
    icon: "lightbulb",
    options: [{ key: "select-template", kind: "creative-template", icon: "folder-tree" }],
  },
  {
    key: "character",
    icon: "circle-user",
    optionGroups: [
      {
        key: "face",
        options: [
          { key: "character-type", kind: "character-face" },
          { key: "gender", kind: "character-face" },
          { key: "ethnicity", kind: "character-face" },
          { key: "hair-head", kind: "character-face" },
          { key: "eye-color", kind: "character-face" },
          { key: "eye-type", kind: "character-face" },
          { key: "eye-features", kind: "character-face" },
          { key: "mouth-teeth", kind: "character-face" },
          { key: "ears", kind: "character-face" },
          { key: "horns", kind: "character-face" },
          { key: "skin-features", kind: "character-face" },
        ],
      },
      {
        key: "body",
        options: [
          { key: "skin-material", kind: "character-body" },
          { key: "skin-texture", kind: "character-body" },
          { key: "body-shape", kind: "character-body" },
          { key: "right-arm", kind: "character-body" },
          { key: "left-arm", kind: "character-body" },
          { key: "left-leg", kind: "character-body" },
          { key: "right-leg", kind: "character-body" },
        ],
      },
      {
        key: "style",
        options: [
          { key: "accessories-markings", kind: "character-style" },
          { key: "render-style", kind: "character-style" },
        ],
      },
    ],
  },
  {
    key: "audio",
    icon: "microphone",
    directKind: "audio",
  },
  {
    key: "storyboard",
    icon: "table",
    directKind: "storyboard-grid",
  },
  {
    key: "upload",
    icon: "upload",
    action: "upload",
  },
];
export const CREATIVE_NODE_KINDS: CreativeNodeKind[] = [
  ...CREATIVE_NODE_CATEGORIES.flatMap((category) => category.items.map((item) => item.kind)),
  "category-picker",
  "image-input",
  "camera",
  "lens",
  "focal-length",
  "aperture",
  "director",
  "creative-template",
  "character-face",
  "character-body",
  "character-style",
  "audio",
  "storyboard-grid",
];

export interface ProfessionalNodePickerTab {
  key: "nodes" | "tools" | "startTab" | "snippets";
  groups: Array<{
    key?: "ai" | "logic" | "transform";
    items: Array<{ kind: ProfessionalNodeKind; label?: string; icon: string }>;
  }>;
}

export const PROFESSIONAL_NODE_PICKER_TABS: ProfessionalNodePickerTab[] = [
  {
    key: "nodes",
    groups: [
      {
        key: "ai",
        items: [
          { kind: "llm", label: "LLM", icon: "wand-magic-sparkles" },
          { kind: "agent", label: "Agent", icon: "robot" },
          { kind: "knowledge-retrieval", icon: "book" },
          { kind: "answer", icon: "message-square" },
          { kind: "question-classifier", icon: "tags" },
          { kind: "parameter-extractor", icon: "table-columns" },
          { kind: "embeddings", icon: "layer-group" },
        ],
      },
      {
        key: "logic",
        items: [
          { kind: "if-else", icon: "code-branch" },
          { kind: "human-input", icon: "user-check" },
          { kind: "iteration", icon: "rotate" },
          { kind: "loop", icon: "repeat" },
        ],
      },
      {
        key: "transform",
        items: [
          { kind: "code", icon: "code" },
          { kind: "template-transform", icon: "file-code" },
          { kind: "variable-aggregator", icon: "layer-group" },
          { kind: "variable-assigner", icon: "equal" },
          { kind: "http-request", icon: "globe" },
          { kind: "list-operator", icon: "list" },
        ],
      },
    ],
  },
  {
    key: "tools",
    groups: [],
  },
  {
    key: "startTab",
    groups: [
      {
        items: [
          { kind: "start", icon: "play" },
          { kind: "trigger-schedule", icon: "clock" },
          { kind: "trigger-webhook", icon: "webhook" },
        ],
      },
    ],
  },
  {
    key: "snippets",
    groups: [],
  },
];

export const PROFESSIONAL_NODE_CATEGORIES: ProfessionalNodeCategory[] = [
  {
    group: "流程控制",
    color: "#3B82F6",
    items: [
      { kind: "start", label: "开始", icon: "play" },
      { kind: "end", label: "结束", icon: "stop" },
      { kind: "answer", label: "直接回答", icon: "message-square" },
      { kind: "if-else", label: "条件分支", icon: "code-branch" },
      { kind: "iteration", label: "迭代", icon: "rotate" },
      { kind: "iteration-start", label: "迭代开始", icon: "log-in" },
      { kind: "loop", label: "循环", icon: "repeat" },
      { kind: "loop-start", label: "循环开始", icon: "log-in" },
      { kind: "loop-end", label: "循环结束", icon: "log-out" },
    ],
  },
  {
    group: "AI",
    color: "#8B5CF6",
    items: [
      { kind: "llm", label: "LLM", icon: "wand-magic-sparkles" },
      { kind: "agent", label: "Agent", icon: "robot" },
      { kind: "agent-v2", label: "Agent V2", icon: "bot" },
      { kind: "question-classifier", label: "问题分类", icon: "tags" },
      { kind: "parameter-extractor", label: "参数提取", icon: "table-columns" },
      { kind: "embeddings", label: "文本嵌入", icon: "layer-group" },
    ],
  },
  {
    group: "知识",
    color: "#06B6D4",
    items: [
      { kind: "knowledge-retrieval", label: "知识检索", icon: "book" },
      { kind: "knowledge-index", label: "知识库索引", icon: "database" },
    ],
  },
  {
    group: "数据",
    color: "#10B981",
    items: [
      { kind: "datasource", label: "数据源", icon: "cylinder" },
      { kind: "code", label: "代码执行", icon: "code" },
      { kind: "http-request", label: "HTTP 请求", icon: "globe" },
      { kind: "template-transform", label: "模板转换", icon: "file-code" },
      { kind: "variable-aggregator", label: "变量聚合", icon: "layer-group" },
      { kind: "variable-assigner", label: "变量赋值", icon: "equal" },
      { kind: "list-operator", label: "列表操作", icon: "list" },
    ],
  },
  {
    group: "触发器",
    color: "#EC4899",
    items: [
      { kind: "trigger-schedule", label: "定时触发", icon: "clock" },
      { kind: "trigger-webhook", label: "Webhook", icon: "webhook" },
      { kind: "trigger-plugin", label: "插件触发", icon: "puzzle" },
    ],
  },
  {
    group: "工具",
    color: "#F59E0B",
    items: [
      { kind: "tool", label: "工具调用", icon: "wrench" },
      { kind: "human-input", label: "人工审批", icon: "user-check" },
    ],
  },
];
