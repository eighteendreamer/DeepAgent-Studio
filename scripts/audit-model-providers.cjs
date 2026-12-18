// P0 lexical inventory. Emit locations and rule IDs only, never source snippets.
// Run from any directory with Node and Git. No network or app configuration.
const { execFileSync } = require("node:child_process");
const { readFileSync } = require("node:fs");
const { resolve } = require("node:path");

const root = resolve(__dirname, "..");
const paths = execFileSync("git", ["ls-files", "-z", "--", "crates", "apps", "packages"], {
  cwd: root,
  encoding: "utf8",
  maxBuffer: 32 * 1024 * 1024,
}).split("\0").filter(path =>
  path.includes("/src/") && !path.includes("/vendor/") &&
  /\.(rs|tsx?|jsx?|mjs|cjs|sql|json)$/.test(path)
);

const rules = {
  deepseek: /deep[_-]?seek|\bdsv4/i,
  openai: /open[_-]?ai|\bgpt[-_]\d|o[134]-mini/i,
  anthropic: /anthropic|claude[-_](opus|sonnet|haiku)|is_claude/i,
  other: /layso|gemini[-_]|mimo|qwen|moonshot|zhipu|["']glm|grok[-_]|kimi[-_]|minimax|mistral|["']cohere|dashscope|openrouter|bedrock|ollama/i,
  capacity: /\b(?:1_?000_?000|272_?000|32_?000|128_?000|131_?072|1_?048_?576)\b|DEFAULT_\w*(?:OUTPUT|CONTEXT)|effective_context_window/,
  images: /MAX_(?:INPUT_IMAGES|IMAGE_BYTES|IMAGE_PIXELS)|image_token_reserve|validate_image_input|validate_image_roles/,
  compatibility: /legacy_|compatib|fallback_|_fallback|inline_thinking_tags|tool_contract|compatible_tools|defer_loading|tool_reference|tool_update/i,
  parameters: /validate_responses_|validate_response_tool_schemas|reasoning_default|thinking_format|thinking_budget|wire_effort|top_logprobs|tool_choice|prompt_cache_key|cache_read_input_tokens|prompt_cache_hit_tokens/,
};
const totals = {};
const rows = [];
const hits = new Set();
const counts = {};
for (const path of paths) {
  const fileTest = /\/(?:tests?|__tests__|fixtures|test_support|mocks)\//.test(path) ||
    /\/(?:terminal_audit|state_retry_audit|context_summary_audit)\.rs$/.test(path) ||
    /(?:[._-](?:tests?|spec|fixture)|\/test_[^/]+)\.\w+$/.test(path);
  const data = /\.(json|sql)$/.test(path);
  const modelArea = /\/deepagent-(?:models|runtime|context|app-core|persistence|harness-protocol)\/src\/|model|provider|settings|chat/i.test(path);
  let testIndent = null;
  let testBlock = false;
  const lines = readFileSync(resolve(root, path), "utf8").split(/\r?\n/);
  for (const [i, line] of lines.entries()) {
    const text = line.trimStart();
    const indent = line.length - text.length;
    // Heuristic for formatted Rust test modules and standalone test functions.
    if (path.endsWith(".rs") && testIndent === null &&
        /^#\[(cfg\(test\)|(?:tokio::)?test(?:\(.*\))?)\]/.test(text)) {
      testIndent = indent;
    }
    const test = fileTest || testIndent !== null;
    if (testIndent !== null && indent === testIndent) {
      if (text.endsWith("{")) testBlock = true;
      if ((testBlock && /^}/.test(text)) || (!testBlock && /[;}]$/.test(text))) {
        testIndent = null;
        testBlock = false;
      }
    }
    const kind = test ? "test" : data ? "data" :
      /^(\/\/|\/\*|\* |-- )/.test(text) ? "comment" : "candidate";
    const tags = Object.keys(rules).filter(tag =>
      (modelArea || ["deepseek", "openai", "anthropic", "other"].includes(tag)) &&
      rules[tag].test(line)
    );
    if (!tags.length) continue;
    totals[kind] = (totals[kind] || 0) + 1;
    if (kind === "candidate") {
      hits.add(path);
      for (const tag of tags) counts[tag] = (counts[tag] || 0) + 1;
    }
    rows.push({ path, line: i + 1, kind, tags });
  }
}
const summary = { scannedFiles: paths.length, candidateFiles: hits.size, lines: totals, candidateTags: counts };
if (process.argv.includes("--json")) {
  console.log(JSON.stringify({ summary, rows }, null, 2));
} else {
  console.log(JSON.stringify(summary));
  if (process.argv.includes("--locations")) {
    for (const row of rows) {
      if (row.kind === "candidate") console.log(`${row.path}:${row.line} ${row.tags.join(",")}`);
    }
  }
}
