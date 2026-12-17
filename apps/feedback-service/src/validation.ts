import sharp from "sharp";
import { z } from "zod";
import { createHash } from "node:crypto";
import { gunzip } from "node:zlib";
import { promisify } from "node:util";

const decompress = promisify(gunzip);
const maxSnapshot = 12 * 1024 * 1024;

export class Problem extends Error {
  status: number;
  constructor(code: string, status = 400) {
    super(code);
    this.status = status;
  }
}
const nonnegative = z.int().nonnegative();
const legacy = z.strictObject({
  schema_version: z.literal(1),
  app_version: z.string().regex(/^\d{1,5}\.\d{1,5}\.\d{1,5}$/),
  os: z.enum(["windows", "macos", "linux"]),
  turns: z
    .array(
      z.strictObject({
        status: z.enum(["succeeded", "failed", "cancelled", "interrupted", "unknown"]),
        truncated: z.boolean(),
        events: z
          .array(
            z.strictObject({
              event: z.enum([
                "run_started",
                "run_completed",
                "run_failed",
                "run_cancelled",
                "responses_request_started",
                "responses_attempt_receipt",
                "responses_failed",
                "responses_incomplete",
                "responses_completed",
                "tool_started",
                "tool_blocked",
                "tool_failed",
                "tool_completed",
              ]),
              ms: nonnegative,
              duration_ms: nonnegative.optional(),
              retry: nonnegative.optional(),
              error: z
                .enum([
                  "first_byte_timeout",
                  "timeout",
                  "stream_idle_timeout",
                  "response_body_idle_timeout",
                  "rate_limit",
                  "network",
                  "authentication",
                  "context_length",
                  "server_error",
                  "cancelled",
                  "other",
                ])
                .optional(),
            }),
          )
          .min(1)
          .max(120),
      }),
    )
    .min(1)
    .max(5),
});
const item = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.literal("message"),
    role: z.enum(["user", "assistant", "developer", "system", "tool", "other"]),
    bytes: nonnegative,
    attachments: nonnegative.optional(),
  }),
  z.strictObject({ kind: z.literal("reasoning"), bytes: nonnegative }),
  z.strictObject({ kind: z.enum(["function_call", "custom_tool_call"]), argument_bytes: nonnegative }),
  z.strictObject({
    kind: z.enum(["function_call_output", "custom_tool_call_output", "web_search_call", "tool_search_call", "tool_search_output"]),
  }),
]);
const usage = z.strictObject({
  prompt_tokens: nonnegative,
  completion_tokens: nonnegative,
  reasoning_tokens: nonnegative,
  total_tokens: nonnegative,
  prompt_cache_hit_tokens: nonnegative,
  prompt_cache_miss_tokens: nonnegative,
});
const oldTurn = legacy.shape.turns.element;
const oldEvent = oldTurn.shape.events.element;
const count = nonnegative.optional();
const event = oldEvent.extend({
  event: oldEvent.shape.event.or(z.enum(["model_first_token", "model_attempt_reset", "responses_usage_received", "ui_action"])),
  error: oldEvent.shape.error.unwrap().or(z.enum([
    "total_timeout", "permission", "overloaded", "model_not_found", "request_too_large",
    "invalid_request", "aborted", "content_filter", "provider_error",
  ])).optional(),
  view: z.enum(["start", "chat", "skills", "knowledge", "plugins", "automation", "remote", "settings", "database", "operations", "plugin"]).optional(),
  action: z.enum([
    "open_view", "send", "stop", "follow_up", "session", "project", "composer", "sidebar", "feedback",
    "scope", "preview", "consent", "submit", "menu", "button", "toggle", "tab", "dialog", "select",
    "ui_error", "unhandled_rejection",
  ]).optional(),
  ...usage.partial().shape,
  step: count, message_count: count, tool_count: count, attempt: count, max_attempts: count,
  request_bytes: count, response_bytes: count, estimated_prompt_tokens: count, first_byte_ms: count,
  first_visible_token_ms: count, stream_gap_max_ms: count, cache_hit_tokens: count, cache_miss_tokens: count,
  tool_schema_tokens: count, tool_result_tokens: count, pruned_chars: count, retry_after_ms: count,
  retrying: z.boolean().optional(), retryable: z.boolean().optional(), compacted: z.boolean().optional(),
  reasoning_effort: z.enum(["default", "none", "minimal", "low", "medium", "high", "xhigh", "max"]).optional(),
  tool_kind: z.enum(["command_execution", "file_read", "file_change", "search", "tool"]).optional(),
  http_status: z.int().min(100).max(599).optional(),
  stage: z.enum(["before_headers", "http", "before_output", "streaming", "terminal"]).optional(),
  request: z.strictObject({
    protocol: z.enum(["responses", "messages", "chat_completions"]).nullable(),
    stream: z.boolean(),
    instructions_bytes: nonnegative,
    max_output_tokens: nonnegative.nullish(),
    tool_count: nonnegative,
    input_count: nonnegative,
    input: z.array(item).max(8),
  }).optional(),
  response: z.strictObject({
    received: z.boolean(),
    finish_reason: z.enum(["stop", "length", "tool_calls", "content_filter", "aborted", "insufficient_system_resource"]).nullish(),
    output_count: nonnegative,
    output: z.array(item).max(8),
    usage: usage.nullish(),
  }).optional(),
});
const identifier = z.string().max(96).regex(/^[a-zA-Z0-9_.:-]+$/)
  .refine(s => !/\.\.|sk[-_]|ghp_|github_pat_|eyj|xox|akia|bearer|password|secret|api_key|authorization/i.test(s));
const label = identifier.optional();
const flag = z.boolean().optional();
const valueKind = z.enum(["string","object","array","number","null","boolean"]);
const shape = z.strictObject({
  kind: valueKind, size: nonnegative,
  fields: z.array(z.strictObject({field:identifier,kind:valueKind,size:nonnegative})),
});
const numeric = z.string().regex(/^-?\d+(\.\d+)?([Ee][+-]?\d+)?$/).max(32).nullable();
const wire = z.strictObject({
  endpoint:z.enum(["responses","messages","chat/completions","custom"]),
  provider:z.enum(["deepseek","openai","anthropic","local","custom"]),
  fields:z.array(identifier),tools:z.array(identifier),
  items:z.array(z.strictObject({
    role:identifier.nullable(),kind:identifier.nullable(),parts:z.array(identifier),tool_calls:nonnegative,
  })),
  stream:z.boolean(),max_tokens:nonnegative.nullable(),temperature:numeric,top_p:numeric,tool_choice:identifier.nullable(),
});
const details = event.extend({
  event:identifier,
  approval:count,started_at:nonnegative.nullish(),finished_at:nonnegative.nullish(),has_result:flag,
  item_index:count,server_id:label,status:label,transport:label,provider_code:label,hook:label,
  stdout_bytes:count,stderr_bytes:count,wire_top_p:numeric.optional(),effective_top_p:numeric.optional(),
  configured_top_p:numeric.optional(),thinking_enabled:flag,tools_enabled:flag,
  action:event.shape.action.unwrap().or(z.literal("select_skill")).optional(),
  error:event.shape.error.unwrap().or(z.enum(["tool_failed","tool_blocked","approval_required"])).optional(),
  tool_kind:label,
  partial:flag, wire:wire.optional(),
  request:event.shape.request.unwrap().extend({input:z.array(item)}).optional(),
  response:event.shape.response.unwrap().extend({output:z.array(item)}).optional(),
  target:label,frames:z.array(z.tuple([nonnegative,nonnegative])).max(32).optional(),
  sequence_number:count,sequence_gap:count,delta_chars:count,bytes:count,chunks:count,chars:count,index:count,
  argument_chars:count,exit_code:z.int().optional(),prompt_len:count,raw_prompt_len:count,effective_prompt_len:count,
  history_messages:count,prior_events:count,toolCount:count,registered_tools:count,visible_tools:count,
  deferred_tools:count,tokens_before:count,tokens_after:count,latency_ms:count,count,startup_attempt:count,
  model_bind_us:count,preflight_tool_count:count,lines:count,
  ok:flag,complete:flag,needs_approval:flag,modified:flag,continued:flag,preflight_abort:flag,
  initial_plan_mode:flag,project_permissions_trusted:flag,has_hooks:flag,has_permissions:flag,
  model:label,model_id:label,provider_model:label,event_type:label,item_type:label,environment:label,
  sandbox_mode:label,sandbox_backend:label,approval_policy:label,fs_access:label,local_execution_mode:label,
  effective_env_mode:label,session_mode:label,input_kind:label,env_mode:label,purpose:label,outcome:label,
  component:label,origin:label,degradation_code:label,operation:label,call:count,response_ref:count,item_ref:count,
  phases_us:z.array(z.strictObject({phase:identifier,us:nonnegative})).optional(),
  sandboxMode:label,sandboxBackend:label,permissionProfile:label,toolSearchMode:label,
  capabilities:z.array(z.strictObject({name:identifier,risk:identifier.nullable(),visible:z.boolean().nullable(),granted:z.boolean().nullable()})).optional(),
  tool:label,arguments:shape.optional(),result:shape.optional(),timed_out:flag,truncated:flag,success:flag,skill:label,
  causes:z.array(identifier).max(16).optional(),
  at_ms:nonnegative,source:z.enum(["runtime","ledger","approval","action"]),category:label,level:label,correlation:count,
  sequence:count,phase:label,state:label,scope:label,risk:label,decided_at:nonnegative.nullish(),expires_at:nonnegative.nullish(),
});
const part=z.discriminatedUnion("kind",[
  z.strictObject({kind:z.enum(["text","reasoning"]),bytes:nonnegative}),
  z.strictObject({kind:z.literal("memories"),count:nonnegative,latency_ms:nonnegative}),
  z.strictObject({kind:z.literal("compaction"),tokens_before:nonnegative,tokens_after:nonnegative}),
  details.omit({source:true,at_ms:true,ms:true}).extend({kind:z.literal("tool"),images:nonnegative}),
]);
const status=oldTurn.shape.status.or(z.enum(["blocked","max_turns","budget_exceeded","context_exhausted"]));
const bundle=legacy.extend({
  schema_version:z.literal(3),arch:identifier,
  turns:z.array(z.strictObject({
    number:nonnegative.nullable(),run:z.int().min(1).max(5),started_at:nonnegative,finished_at:nonnegative.nullable(),
    log_count:nonnegative,ledger_count:nonnegative,status,truncated:z.boolean(),
    missing:z.array(z.enum(["runtime_logs","run_events","conversation","wire_request","exchange_items"])).optional(),
    messages:z.array(z.strictObject({
      role:z.enum(["user","assistant"]),bytes:nonnegative,parts:z.array(part),
      attachments:z.array(z.strictObject({kind:identifier,bytes:nonnegative})),
    })),
    events:z.array(details).max(100000),
  })).min(1).max(5),
});
export type Bundle = z.infer<typeof bundle>;
const diagnostic = z.discriminatedUnion("schema_version", [
  legacy,
  bundle,
  legacy.extend({
    schema_version: z.literal(2),
    turns: z.array(oldTurn.extend({
      status,
      events: z.array(event).min(1).max(120),
    })).min(1).max(5),
  }),
]);
const fields = z.strictObject({
  id: z.uuidv4(),
  kind: z.enum(["bug", "idea", "other"]),
  description: z.string().trim().min(1).max(2000),
  email: z.email().max(254).optional(),
  consent: z.enum(["true", "false"]),
});
export type Feedback = z.infer<typeof fields> & {
  images: File[];
  digest: string;
  report?: z.infer<typeof diagnostic>;
  snapshot?: string;
};
export async function validate(form: FormData): Promise<Feedback> {
  const data: Record<string, string> = Object.create(null);
  const images: File[] = [];
  let packed: File | undefined;
  for (const [key, v] of form) {
    if (key === "screenshot" && v instanceof File) {
      if (images.length >= 3 || !v.size || v.size > 5 * 1024 * 1024) throw new Problem("image");
      images.push(v);
    } else if (key === "snapshot_gzip" && v instanceof File && !packed && v.type === "application/gzip") {
      packed = v;
    } else if (typeof v === "string" && !(key in data)) data[key] = v;
    else throw new Problem("invalid");
  }
  const { snapshot: wireSnapshot, ...raw } = data;
  // Multipart text fields normalize line endings to CRLF. Restore the Rust preview.
  if (packed && wireSnapshot !== undefined) throw new Problem("invalid");
  let snapshot = wireSnapshot?.replace(/\r\n/g, "\n");
  const parsed = fields.safeParse(raw);
  if (!parsed.success) throw new Problem("invalid");
  const meta = parsed.data;
  const attached = !!packed || snapshot !== undefined;
  if ((meta.consent === "true") !== attached || (attached && meta.kind !== "bug"))
    throw new Problem("consent");
  if (packed) {
    if (packed.size > maxSnapshot) throw new Problem("size", 413);
    try {
      const bytes = await decompress(await packed.arrayBuffer(), { maxOutputLength: maxSnapshot });
      snapshot = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ERR_BUFFER_TOO_LARGE") throw new Problem("size", 413);
      throw new Problem("diagnostic");
    }
  }
  let report;
  if (snapshot !== undefined) {
    const size = Buffer.byteLength(snapshot);
    if (size > maxSnapshot) throw new Problem("size",413);
    try {
      const rawReport=JSON.parse(snapshot);
      if (rawReport?.schema_version!==3 && size > 256 * 1024) throw new Problem("diagnostic");
      report = diagnostic.parse(rawReport);
      // Reject hidden duplicate keys, including nested ones, without parsing twice.
      if (JSON.stringify(rawReport, null, report.schema_version === 3 ? 0 : 2) !== snapshot)
        throw new Problem("diagnostic");
    } catch {
      throw new Problem("diagnostic");
    }
  }
  const hash = createHash("sha256").update(JSON.stringify([meta, snapshot]));
  for (const image of images)
    hash.update(
      createHash("sha256")
        .update(new Uint8Array(await image.arrayBuffer()))
        .digest(),
    );
  return { ...meta, images, snapshot, report, digest: hash.digest("hex") };
}

// Decode only supported raster formats and strip source metadata and names before upload.
export async function cleanImage(file: File): Promise<Blob> {
  const buf = Buffer.from(await file.arrayBuffer());
  const mime = buf.subarray(0, 8).equals(Buffer.from("89504e470d0a1a0a", "hex"))
    ? "image/png"
    : buf[0] === 255 && buf[1] === 216 && buf[2] === 255
      ? "image/jpeg"
      : buf.toString("ascii", 0, 4) === "RIFF" && buf.toString("ascii", 8, 12) === "WEBP"
        ? "image/webp"
        : "";
  if (!mime || mime !== file.type) throw new Problem("image");
  try {
    const output = await sharp(buf, { limitInputPixels: 24_000_000, failOn: "warning" })
      .autoOrient()
      .webp({ quality: 92 })
      .toBuffer();
    if (output.length > 5 * 1024 * 1024) throw new Problem("image");
    return new Blob([new Uint8Array(output)], { type: "image/webp" });
  } catch {
    throw new Problem("image");
  }
}
