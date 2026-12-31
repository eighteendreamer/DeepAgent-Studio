import i18n from "../../../i18n";
import type { NodeConfigSchema, ProfessionalNodeKind } from "../types";

function text(title: string, defaultValue = ""): NodeConfigSchema {
  return { type: "string", title, default: defaultValue };
}

function choice(
  title: string,
  options: Record<string, string>,
  defaultValue: string,
): NodeConfigSchema {
  return {
    type: "string",
    title,
    enum: Object.keys(options),
    "x-enum-labels": Object.values(options),
    default: defaultValue,
  };
}

function variable(title: string, types?: string[]): NodeConfigSchema {
  return {
    ...text(title),
    "x-widget": "variable",
    ...(types ? { "x-variable-types": types } : {}),
  };
}

function list(title: string, items: NodeConfigSchema, defaultValue: unknown[] = []): NodeConfigSchema {
  return { type: "array", title, items, default: defaultValue };
}

function dictionary(title: string): NodeConfigSchema {
  return { type: "object", title, default: {}, additionalProperties: true, "x-widget": "json" };
}

function nodeSchema(
  title: string,
  properties: Record<string, NodeConfigSchema>,
  description?: string,
): NodeConfigSchema {
  return {
    type: "object",
    title,
    ...(description ? { description } : {}),
    properties: {
      description: { ...text(i18n.t("canvas.nodeSchema.nodeDescription")), "x-widget": "textarea" },
      ...properties,
    },
  };
}

type NodeSchemas = Record<ProfessionalNodeKind, NodeConfigSchema>;

// Only display metadata changes with the locale. Do not rebuild node data or editor drafts.
let cache: { language: string; schemas: NodeSchemas } | undefined;

export function getNodeConfigSchemas(): NodeSchemas {
  if (!cache || cache.language !== i18n.language) {
    cache = { language: i18n.language, schemas: buildSchemas() };
  }
  return cache.schemas;
}

function buildSchemas(): NodeSchemas {
  const VARIABLE_TYPES = {
    string: i18n.t("canvas.picker.categories.text"),
    number: i18n.t("canvas.nodeSchema.number"),
    boolean: i18n.t("canvas.nodeSchema.boolean"),
    object: i18n.t("canvas.nodeSchema.object"),
    array: i18n.t("canvas.nodeSchema.array"),
    file: i18n.t("canvas.nodeSchema.file"),
  };

  function variableType(types: Array<keyof typeof VARIABLE_TYPES>): NodeConfigSchema {
    return choice(i18n.t("canvas.nodeSchema.type"), Object.fromEntries(types.map((type) => [type, VARIABLE_TYPES[type]])), "string");
  }

  const VARIABLE_DECLARATION_PROPERTIES: Record<string, NodeConfigSchema> = {
    name: { ...text(i18n.t("canvas.nodeSchema.variableName")), minLength: 1, pattern: "^(?!__proto__$|constructor$|prototype$)[A-Za-z_][A-Za-z0-9_]*$", description: i18n.t("canvas.nodeSchema.nameHint") },
    type: variableType(["string", "number", "boolean", "array", "object"]),
    description: { ...text(i18n.t("canvas.nodeSchema.variableDescription")), "x-widget": "textarea" },
    required: { type: "boolean", title: i18n.t("canvas.nodeSchema.required"), default: true },
  };

  const VARIABLE_DECLARATION: NodeConfigSchema = {
    type: "object",
    title: i18n.t("canvas.nodeSchema.variableDeclaration"),
    properties: VARIABLE_DECLARATION_PROPERTIES,
    required: ["name", "type"],
  };

  const OUTPUT_DECLARATION: NodeConfigSchema = {
    type: "object",
    title: i18n.t("canvas.nodeSchema.outputDeclaration"),
    properties: {
      name: VARIABLE_DECLARATION_PROPERTIES.name,
      type: variableType(["string", "number", "object", "array"]),
      description: VARIABLE_DECLARATION_PROPERTIES.description,
    },
    required: ["name", "type"],
  };

  const VARIABLE_BINDING: NodeConfigSchema = {
    type: "object",
    title: i18n.t("canvas.nodeSchema.variableBinding"),
    properties: {
      name: VARIABLE_DECLARATION_PROPERTIES.name,
      value: variable(i18n.t("canvas.nodeSchema.variableValueOrReference")),
    },
    required: ["name", "value"],
  };

  const MODEL: NodeConfigSchema = { ...text(i18n.t("canvas.outpaint.model")), "x-widget": "model" };

  const CHAT_MODEL: NodeConfigSchema = { ...MODEL, default: "" };

  const TOOL: NodeConfigSchema = { ...text(i18n.t("canvas.picker.professional.tools")), "x-widget": "tool" };

  const RETRIEVAL_MODE = choice(i18n.t("canvas.nodeSchema.retrievalMode"), {
    semantic: i18n.t("canvas.nodeSchema.semanticSearch"),
    keyword: i18n.t("canvas.nodeSchema.keywordSearch"),
    hybrid: i18n.t("canvas.nodeSchema.hybridSearch"),
  }, "semantic");

  const CONDITION_ITEM: NodeConfigSchema = {
    type: "object",
    title: i18n.t("canvas.nodeSchema.condition"),
    properties: {
      variable: variable(i18n.t("canvas.nodeSchema.comparisonVariable")),
      operator: choice(i18n.t("canvas.nodeSchema.operator"), {
        is: i18n.t("canvas.nodeSchema.equals"),
        "is-not": i18n.t("canvas.nodeSchema.doesNotEqual"),
        contains: i18n.t("canvas.nodeSchema.contains"),
        "not-contains": i18n.t("canvas.nodeSchema.doesNotContain"),
        "starts-with": i18n.t("canvas.nodeSchema.startsWith"),
        "ends-with": i18n.t("canvas.nodeSchema.endsWith"),
        empty: i18n.t("canvas.nodeSchema.isEmpty"),
        "not-empty": i18n.t("canvas.nodeSchema.isNotEmpty"),
        gt: i18n.t("canvas.nodeSchema.greaterThan"),
        gte: i18n.t("canvas.nodeSchema.greaterThanOrEqualTo"),
        lt: i18n.t("canvas.nodeSchema.lessThan"),
        lte: i18n.t("canvas.nodeSchema.lessThanOrEqualTo"),
      }, "is"),
      value: text(i18n.t("canvas.nodeSchema.comparisonValue")),
    },
    required: ["variable", "operator", "value"],
  };

  const CONDITION_GROUP: NodeConfigSchema = {
    type: "object",
    title: i18n.t("canvas.picker.professional.if-else"),
    properties: {
      id: {
        type: "string",
        title: i18n.t("canvas.nodeSchema.branchId"),
        format: "uuid",
        readOnly: true,
        description: i18n.t("canvas.nodeSchema.branchHint"),
      },
      logic: choice(i18n.t("canvas.nodeSchema.conditionLogic"), { and: i18n.t("canvas.nodeSchema.matchAll"), or: i18n.t("canvas.nodeSchema.matchAny") }, "and"),
      items: list(i18n.t("canvas.nodeSchema.conditions"), CONDITION_ITEM, [{ variable: "", operator: "is", value: "" }]),
    },
    required: ["id", "logic", "items"],
  };

  return {
    start: nodeSchema(i18n.t("canvas.picker.professional.startTab"), {
      inputVariables: list(i18n.t("canvas.nodeSchema.inputVariables"), {
        ...VARIABLE_DECLARATION,
        properties: {
          ...VARIABLE_DECLARATION_PROPERTIES,
          type: variableType(["string", "number", "boolean", "object", "array", "file"]),
          default: {
            title: i18n.t("canvas.nodeSchema.defaultValue"),
            description: i18n.t("canvas.nodeSchema.defaultHint"),
            "x-widget": "json",
          },
          options: {
            type: "array",
            title: i18n.t("canvas.nodeSchema.allowedValues"),
            description: i18n.t("canvas.nodeSchema.optionsHint"),
            items: { type: "string", title: i18n.t("canvas.nodeSchema.option") },
            "x-visible-when": { field: "type", value: "string" },
          },
          minLength: {
            type: "integer",
            title: i18n.t("canvas.nodeSchema.minimumLength"),
            description: i18n.t("canvas.nodeSchema.minLengthHint"),
            minimum: 0,
            "x-visible-when": { field: "type", value: "string" },
          },
          maxLength: {
            type: "integer",
            title: i18n.t("canvas.nodeSchema.maximumLength"),
            description: i18n.t("canvas.nodeSchema.maxLengthHint"),
            minimum: 0,
            "x-visible-when": { field: "type", value: "string" },
          },
          minimum: {
            type: "number",
            title: i18n.t("canvas.nodeSchema.minimum"),
            "x-visible-when": { field: "type", value: "number" },
          },
          maximum: {
            type: "number",
            title: i18n.t("canvas.nodeSchema.maximum"),
            "x-visible-when": { field: "type", value: "number" },
          },
        },
      }),
    }),
    end: nodeSchema(i18n.t("canvas.nodeSchema.end"), {
      outputVariables: list(i18n.t("canvas.nodeOutput.variables"), {
        type: "object",
        title: i18n.t("canvas.nodeOutput.variables"),
        properties: {
          name: VARIABLE_DECLARATION_PROPERTIES.name,
          type: variableType(["string", "number", "object", "array"]),
          value: variable(i18n.t("canvas.nodeSchema.outputValueOrReference")),
        },
        required: ["name", "type", "value"],
      }),
    }),
    "if-else": nodeSchema(i18n.t("canvas.picker.professional.if-else"), {
      conditions: list(i18n.t("canvas.nodeSchema.branches"), CONDITION_GROUP, [
        { id: "if", logic: "and", items: [{ variable: "", operator: "is", value: "" }] },
      ]),
    }),
    iteration: nodeSchema(i18n.t("canvas.picker.professional.iteration"), {
      inputVariable: variable(i18n.t("canvas.nodeSchema.inputArrayVariable"), ["array"]),
      outputVariable: text(i18n.t("canvas.nodeSchema.outputVariableName")),
      parallel: { type: "boolean", title: i18n.t("canvas.nodeSchema.runInParallel"), default: false },
      maxConcurrency: {
        type: "integer",
        title: i18n.t("canvas.nodeSchema.concurrencyLimit"),
        default: 1,
        minimum: 1,
        maximum: 50,
        "x-visible-when": { field: "parallel", value: true },
      },
      errorHandling: choice(i18n.t("canvas.nodeSchema.errorHandling"), {
        terminate: i18n.t("canvas.nodeSchema.terminate"),
        continue: i18n.t("canvas.nodeSchema.skipAndContinue"),
        remove: i18n.t("canvas.nodeSchema.removeFailedOutputs"),
      }, "terminate"),
      flatten: { type: "boolean", title: i18n.t("canvas.nodeSchema.flattenOutput"), default: false },
    }),
    llm: nodeSchema(i18n.t("canvas.nodeSchema.largeLanguageModel"), {
      llmModel: CHAT_MODEL,
      llmSystemPrompt: { ...text(i18n.t("canvas.nodeSchema.systemPrompt")), "x-widget": "textarea" },
      llmPrompt: { ...text(i18n.t("canvas.nodeSchema.userPrompt")), "x-widget": "textarea" },
      llmDocuments: {
        type: "array", title: i18n.t("canvas.nodeSchema.documentAttachments"), default: [], maxItems: 5, "x-widget": "documents",
        description: i18n.t("canvas.nodeSchema.documentsHint"),
        items: {
          type: "object", required: ["reference", "name"], additionalProperties: false,
          properties: { reference: { type: "string", pattern: "^artifact://.+$" }, name: { type: "string", minLength: 1 } },
        },
      },
      llmTemperature: { type: "number", title: i18n.t("canvas.nodeSchema.temperature"), default: 0.7, minimum: 0, maximum: 2 },
      llmMaxTokens: { type: "integer", title: i18n.t("canvas.nodeSchema.maximumOutputTokens"), default: 4096, minimum: 1, maximum: 128000 },
    }),
    agent: nodeSchema(i18n.t("canvas.nodeSchema.agent"), {
      agentStrategy: choice(i18n.t("canvas.nodeSchema.strategy"), { "function-call": i18n.t("canvas.nodeSchema.functionCalling"), react: i18n.t("canvas.nodeSchema.reactStrategy") }, "function-call"),
      agentSystemPrompt: { ...text(i18n.t("canvas.nodeSchema.systemPrompt")), "x-widget": "textarea" },
      agentTask: { ...text(i18n.t("canvas.nodeSchema.taskInstructions")), "x-widget": "textarea" },
      agentTools: list(i18n.t("canvas.picker.professional.tools"), TOOL),
    }),
    "question-classifier": nodeSchema(i18n.t("canvas.nodeSchema.questionClassifier"), {
      classifierModel: CHAT_MODEL,
      classifierInput: variable(i18n.t("canvas.nodeSchema.inputQuery"), ["string"]),
      classifierClasses: list(i18n.t("canvas.creativeLibrary.category"), {
        type: "object",
        title: i18n.t("canvas.creativeLibrary.category"),
        properties: {
          name: text(i18n.t("canvas.nodeSchema.categoryName")),
          description: { ...text(i18n.t("canvas.nodeSchema.categoryDescription")), "x-widget": "textarea" },
        },
        required: ["name"],
      }, [
        { name: "分类1", description: "" },
        { name: "分类2", description: "" },
      ]),
      classifierInstruction: { ...text(i18n.t("canvas.nodeSchema.classificationInstructions")), "x-widget": "textarea" },
    }),
    "parameter-extractor": nodeSchema(i18n.t("canvas.nodeSchema.parameterExtractor"), {
      extractorModel: CHAT_MODEL,
      extractorInput: variable(i18n.t("canvas.nodeSchema.inputVariables")),
      extractorParams: list(i18n.t("canvas.nodeSchema.parametersToExtract"), VARIABLE_DECLARATION, [
        { name: "", type: "string", description: "", required: true },
      ]),
      extractorInstruction: { ...text(i18n.t("canvas.nodeSchema.extractionInstructions")), "x-widget": "textarea" },
      reasoningMode: { type: "boolean", title: i18n.t("canvas.nodeSchema.reasoningMode"), default: false },
    }),
    embeddings: nodeSchema(i18n.t("canvas.picker.professional.embeddings"), {
      embeddingModel: { ...MODEL, title: i18n.t("canvas.nodeSchema.embeddingModel"), "x-model-scenario": "embedding" },
      texts: list(i18n.t("canvas.nodeSchema.textList"), text(i18n.t("canvas.picker.categories.text")), [""]),
    }, i18n.t("canvas.nodeSchema.embeddingHint")),
    "knowledge-retrieval": nodeSchema(i18n.t("canvas.picker.professional.knowledge-retrieval"), {
      knowledgeBaseId: choice(i18n.t("canvas.nodeSchema.knowledgeScope"), { project: i18n.t("canvas.nodeSchema.currentProject"), global: i18n.t("canvas.nodeSchema.sharedGlobally"), mixed: i18n.t("canvas.nodeSchema.projectAndSharedKnowledge"), "": i18n.t("canvas.nodeSchema.legacyScope") }, "project"),
      knowledgeTopK: { type: "integer", title: i18n.t("canvas.nodeSchema.resultsToRetrieve"), default: 3, minimum: 1, maximum: 20 },
      queryVariable: variable(i18n.t("canvas.nodeSchema.queryVariable"), ["string"]),
      retrievalMode: RETRIEVAL_MODE,
      scoreThreshold: { type: "number", title: i18n.t("canvas.nodeSchema.scoreThreshold"), default: 0.5 },
      rerankModel: text(i18n.t("canvas.nodeSchema.rerankingModel")),
    }),
    code: nodeSchema(i18n.t("canvas.picker.professional.code"), {
      codeLanguage: choice(i18n.t("canvas.nodeSchema.language"), { javascript: "JavaScript", python: "Python" }, "javascript"),
      codeScript: { ...text(i18n.t("canvas.nodeSchema.code")), "x-widget": "code" },
      codeInputVariables: list(i18n.t("canvas.nodeSchema.inputVariables"), VARIABLE_BINDING),
      codeOutputVariables: list(i18n.t("canvas.nodeSchema.outputDeclaration"), {
        ...OUTPUT_DECLARATION,
        properties: {
          ...OUTPUT_DECLARATION.properties,
          type: VARIABLE_DECLARATION_PROPERTIES.type,
        },
      }),
    }),
    "http-request": nodeSchema(i18n.t("canvas.picker.professional.http-request"), {
      httpMethod: choice(i18n.t("canvas.nodeSchema.requestMethod"), { GET: "GET", POST: "POST", PUT: "PUT", DELETE: "DELETE" }, "GET"),
      httpUrl: text(i18n.t("canvas.nodeSchema.requestUrl")),
      httpHeaders: { ...dictionary(i18n.t("canvas.nodeSchema.requestHeaders")), additionalProperties: { type: "string", title: i18n.t("canvas.nodeSchema.headerValue") } },
      httpBody: { ...text(i18n.t("canvas.nodeSchema.requestBody")), "x-widget": "textarea" },
      httpTimeout: { type: "integer", title: i18n.t("canvas.nodeSchema.timeout"), default: 30, minimum: 1 },
      httpRetryCount: { type: "integer", title: i18n.t("canvas.nodeSchema.retryCount"), default: 0, minimum: 0 },
    }),
    "template-transform": nodeSchema(i18n.t("canvas.picker.professional.template-transform"), {
      templateInputVariables: list(i18n.t("canvas.nodeSchema.inputVariables"), VARIABLE_BINDING),
      templateScript: { ...text(i18n.t("canvas.nodeSchema.jinjaTemplate")), "x-widget": "code" },
    }),
    "variable-aggregator": { ...nodeSchema(i18n.t("canvas.nodeSchema.variableAggregator"), {
      aggregatorOutputType: { ...variableType(["string", "number", "array", "object"]),
        description: i18n.t("canvas.nodeSchema.aggregateHint"),
      },
      aggregatorVariables: { ...list(i18n.t("canvas.nodeSchema.variablesToAggregate"), {
        ...variable(i18n.t("canvas.nodeSchema.variableReference")), pattern: "^\\{\\{#[A-Za-z0-9_-]+(?:\\.[A-Za-z0-9_]+)+#\\}\\}$",
      }), minItems: 1 },
    }, i18n.t("canvas.nodeSchema.aggregateHint") + " " + i18n.t("canvas.nodeSchema.aggregateRules")),
      required: ["aggregatorOutputType", "aggregatorVariables"],
    },
    tool: nodeSchema(i18n.t("canvas.nodeSchema.toolCall"), {
      toolId: { ...TOOL, title: i18n.t("canvas.nodeSchema.toolId") },
      toolParams: {
        ...dictionary(i18n.t("canvas.nodeSchema.toolParameters")),
        description: i18n.t("canvas.nodeSchema.toolHint"),
      },
    }, i18n.t("canvas.nodeSchema.toolReserved")),
    "human-input": nodeSchema(i18n.t("canvas.nodeSchema.humanApproval"), {
      humanInputFields: list(i18n.t("canvas.nodeSchema.formFields"), {
        type: "object",
        title: i18n.t("canvas.nodeSchema.formFields"),
        properties: {
          name: { ...VARIABLE_DECLARATION_PROPERTIES.name, title: i18n.t("canvas.nodeSchema.fieldName") },
          type: variableType(["string", "number", "boolean", "file"]),
          label: text(i18n.t("canvas.nodeSchema.displayLabel")),
          required: VARIABLE_DECLARATION_PROPERTIES.required,
        },
        required: ["name", "type", "label", "required"],
      }, [{ name: "", type: "string", label: "", required: true }]),
      humanInputPrompt: { ...text(i18n.t("canvas.nodeSchema.prompt")), "x-widget": "textarea" },
      timeoutSeconds: {
        type: "integer",
        title: i18n.t("canvas.nodeSchema.waitTimeout"),
        description: i18n.t("canvas.nodeSchema.positiveHint"),
        minimum: 1,
      },
    }),
    answer: {
      ...nodeSchema(i18n.t("canvas.nodeSchema.directAnswer"), {
        answerTemplate: { ...text(i18n.t("canvas.nodeSchema.answerTemplate")), minLength: 1, pattern: "\\S", "x-widget": "textarea", description: i18n.t("canvas.nodeSchema.answerHint", { variable: "{{variable}}", reference: "{{#node.output#}}" }) },
        answerVariables: list(i18n.t("canvas.nodeSchema.templateVariables"), VARIABLE_BINDING),
      }),
      required: ["answerTemplate"],
    },
    "iteration-start": nodeSchema(i18n.t("canvas.nodeSchema.iterationStart"), {}, i18n.t("canvas.nodeSchema.iterationHint")),
    loop: nodeSchema(i18n.t("canvas.picker.professional.loop"), {
      loopVariable: variable(i18n.t("canvas.nodeSchema.loopVariable")),
      loopCondition: text(i18n.t("canvas.nodeSchema.stopCondition")),
      loopMaxIterations: { type: "integer", title: i18n.t("canvas.nodeSchema.maximumIterations"), default: 100, minimum: 1, maximum: 10000 },
      errorHandling: choice(i18n.t("canvas.nodeSchema.errorHandling"), { terminate: i18n.t("canvas.nodeSchema.terminate"), continue: i18n.t("canvas.nodeSchema.skipAndContinue") }, "terminate"),
    }),
    "loop-start": nodeSchema(i18n.t("canvas.nodeSchema.loopStart"), {}, i18n.t("canvas.nodeSchema.loopStartHint")),
    "loop-end": nodeSchema(i18n.t("canvas.nodeSchema.loopEnd"), {}, i18n.t("canvas.nodeSchema.loopEndHint")),
    "agent-v2": nodeSchema(i18n.t("canvas.nodeSchema.agentV2"), {
      agentV2Model: CHAT_MODEL,
      agentV2SystemPrompt: { ...text(i18n.t("canvas.nodeSchema.systemPrompt")), "x-widget": "textarea" },
      agentV2Task: { ...text(i18n.t("canvas.nodeSchema.taskDescription")), "x-widget": "textarea" },
      agentV2Tools: list(i18n.t("canvas.picker.professional.tools"), TOOL),
      agentV2Outputs: list(i18n.t("canvas.nodeSchema.declaredOutputs"), OUTPUT_DECLARATION),
      agentV2Memory: { type: "boolean", title: i18n.t("canvas.nodeSchema.memory"), default: false },
    }),
    "document-extractor": nodeSchema(i18n.t("canvas.nodeSchema.documentExtraction"), {
      docExtractorFileVariable: variable(i18n.t("canvas.nodeSchema.fileVariable"), ["file", "array"]),
      docExtractorIsArray: { type: "boolean", title: i18n.t("canvas.nodeSchema.inputIsAFileArray"), default: false },
    }),
    "variable-assigner": nodeSchema(i18n.t("canvas.picker.professional.variable-assigner"), {
      assignerTarget: variable(i18n.t("canvas.nodeSchema.targetVariable")),
      assignerMode: choice(i18n.t("canvas.nodeSchema.writeMode"), {
        set: i18n.t("canvas.nodeSchema.assign"),
        increment: i18n.t("canvas.nodeSchema.increment"),
        decrement: i18n.t("canvas.nodeSchema.decrement"),
        multiply: i18n.t("canvas.nodeSchema.multiplyBy"),
        divide: i18n.t("canvas.nodeSchema.divideBy"),
        clear: i18n.t("canvas.drawing.clear"),
        "remove-first": i18n.t("canvas.nodeSchema.removeFirstItem"),
        "remove-last": i18n.t("canvas.nodeSchema.removeLastItem"),
      }, "set"),
      assignerValue: variable(i18n.t("canvas.nodeSchema.valueOrReferenceToWrite")),
    }),
    "list-operator": nodeSchema(i18n.t("canvas.picker.professional.list-operator"), {
      listOperatorInput: variable(i18n.t("canvas.nodeSchema.inputList"), ["array"]),
      listOperatorAction: choice(i18n.t("canvas.nodeSchema.operation"), { filter: i18n.t("canvas.nodeSchema.filter"), map: i18n.t("canvas.nodeSchema.mapFields"), sort: i18n.t("canvas.nodeSchema.sort"), limit: i18n.t("canvas.nodeSchema.limit") }, "filter"),
      listOperatorCondition: text(i18n.t("canvas.nodeSchema.filterOrMappingCondition")),
      listOperatorExtractField: {
        ...text(i18n.t("canvas.nodeSchema.fieldToExtract")),
        "x-visible-when": { field: "listOperatorAction", value: "map" },
      },
      listOperatorOrderBy: {
        ...text(i18n.t("canvas.nodeSchema.sortBy")),
        "x-visible-when": { field: "listOperatorAction", value: "sort" },
      },
      listOperatorLimit: { type: "integer", title: i18n.t("canvas.nodeSchema.itemLimit"), default: 0, minimum: 0 },
    }),
    "trigger-schedule": nodeSchema(i18n.t("canvas.nodeSchema.scheduledTrigger"), {
      scheduleFrequency: choice(i18n.t("canvas.nodeSchema.frequency"), {
        minutely: i18n.t("canvas.nodeSchema.everyMinute"),
        hourly: i18n.t("canvas.nodeSchema.hourly"),
        daily: i18n.t("canvas.nodeSchema.daily"),
        weekly: i18n.t("canvas.nodeSchema.weekly"),
        monthly: i18n.t("canvas.nodeSchema.monthly"),
        custom: i18n.t("canvas.nodeSchema.customCron"),
      }, "daily"),
      scheduleTime: {
        ...text(i18n.t("canvas.nodeSchema.triggerTime"), "09:00"),
        description: i18n.t("canvas.nodeSchema.timeHint"),
      },
      scheduleTimezone: text(i18n.t("canvas.nodeSchema.timeZone"), "Asia/Shanghai"),
      scheduleCron: {
        ...text(i18n.t("canvas.nodeSchema.cronExpression")),
        "x-visible-when": { field: "scheduleFrequency", value: "custom" },
      },
      scheduleDayOfWeek: {
        ...list(i18n.t("canvas.nodeSchema.weekday"), { type: "string", title: i18n.t("canvas.nodeSchema.weekdayValue"), description: i18n.t("canvas.nodeSchema.weekdayHint") }),
        "x-visible-when": { field: "scheduleFrequency", value: "weekly" },
      },
    }, i18n.t("canvas.nodeSchema.scheduleReserved")),
    "trigger-webhook": nodeSchema(i18n.t("canvas.nodeSchema.webhookTrigger"), {
      webhookMethod: choice(i18n.t("canvas.nodeSchema.requestMethod"), { GET: "GET", POST: "POST", PUT: "PUT" }, "POST"),
      webhookPath: text(i18n.t("canvas.nodeSchema.path")),
      webhookHeaders: dictionary(i18n.t("canvas.nodeSchema.requestHeaders")),
      webhookAuthType: choice(i18n.t("canvas.nodeSchema.authenticationMethod"), {
        none: i18n.t("canvas.nodeSchema.none"),
        bearer: i18n.t("canvas.nodeSchema.bearerToken"),
        hmac: i18n.t("canvas.nodeSchema.hmacSignature"),
        basic: i18n.t("canvas.nodeSchema.basicAuthentication"),
      }, "none"),
      webhookAuthSecret: {
        ...text(i18n.t("canvas.nodeSchema.authenticationSecret")),
        "x-widget": "password",
        description: i18n.t("canvas.nodeSchema.authHint"),
      },
      webhookAsync: { type: "boolean", title: i18n.t("canvas.nodeSchema.asyncMode"), default: false },
    }, i18n.t("canvas.nodeSchema.webhookReserved")),
    "trigger-plugin": nodeSchema(i18n.t("canvas.nodeSchema.pluginTrigger"), {
      pluginProvider: text(i18n.t("canvas.nodeSchema.pluginProvider")),
      pluginEvent: text(i18n.t("canvas.nodeSchema.pluginEvent")),
      pluginParams: {
        ...dictionary(i18n.t("canvas.nodeSchema.pluginParameters")),
        description: i18n.t("canvas.nodeSchema.pluginHint"),
      },
      pluginCredentialId: text(i18n.t("canvas.nodeSchema.credentialId")),
    }, i18n.t("canvas.nodeSchema.pluginReserved")),
    datasource: nodeSchema(i18n.t("canvas.nodeSchema.dataSource"), {
      datasourceType: choice(i18n.t("canvas.nodeSchema.dataSourceType"), {
        api: "API",
        database: i18n.t("canvas.nodeSchema.database"),
        storage: i18n.t("canvas.nodeSchema.objectStorage"),
        plugin: i18n.t("canvas.nodeSchema.plugins"),
      }, "api"),
      datasourcePlugin: text(i18n.t("canvas.nodeSchema.pluginOrConnector")),
      datasourceParams: {
        ...dictionary(i18n.t("canvas.nodeSchema.dataSourceParameters")),
        description: i18n.t("canvas.nodeSchema.sourceHint"),
      },
      datasourceCredentialId: text(i18n.t("canvas.nodeSchema.credentialId")),
      datasourceExtensions: list(i18n.t("canvas.nodeSchema.fileExtensionFilter"), { type: "string", title: i18n.t("canvas.nodeSchema.fileExtension") }),
    }, i18n.t("canvas.nodeSchema.sourceReserved")),
    "knowledge-index": nodeSchema(i18n.t("canvas.nodeSchema.knowledgeIndex"), {
      indexSourceVariable: variable(i18n.t("canvas.nodeSchema.sourceVariable")),
      indexChunkSize: { type: "integer", title: i18n.t("canvas.nodeSchema.chunkSize"), default: 500, minimum: 100, maximum: 4000 },
      indexChunkOverlap: { type: "integer", title: i18n.t("canvas.nodeSchema.chunkOverlap"), default: 50, minimum: 0, maximum: 1000 },
      indexEmbeddingModel: text(i18n.t("canvas.nodeSchema.embeddingModel")),
      indexRetrievalMode: RETRIEVAL_MODE,
      indexKeywords: { type: "integer", title: i18n.t("canvas.nodeSchema.keywordCount"), default: 0, minimum: 0, maximum: 20 },
    }, i18n.t("canvas.nodeSchema.indexReserved")),
  };
}
