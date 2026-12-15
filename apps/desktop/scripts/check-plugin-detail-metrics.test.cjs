const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");

const source = readFileSync(
  join(__dirname, "..", "src", "components", "PluginsViewReal.tsx"),
  "utf8",
);

test("plugin detail metrics use fixed compact cards", () => {
  assert.match(source, /className="mb-8 flex flex-wrap gap-2"/);
  for (const label of ["技能", "MCP", "钩子", "命令", "应用", "样式"]) {
    assert.match(source, new RegExp(`Metric label="${label}"`));
  }
  assert.match(source, /h-14 w-\[102px\] shrink-0 rounded-md/);
});

test("plugin detail uses one state switch and compact contribution tags", () => {
  assert.match(source, /checked=\{plugin\.enabled\}[\s\S]*?aria-label=\{`\$\{plugin\.display_name\} 插件`\}/);
  assert.match(source, /<div className="flex flex-wrap gap-2">[\s\S]*?inline-flex items-center gap-2 rounded-full border/);
  assert.doesNotMatch(source, /contributionDetails\(/);
  assert.doesNotMatch(source, /<Button\s+onClick=\{onRemove\}/);
  assert.match(source, /plugin\.origin === "personal" && \([\s\S]*?<DropdownMenuItem className="text-red-600" onSelect=\{onRemove\}>\s*卸载插件/);
});

test("plugin list and detail preserve the configured workspace background", () => {
  const classes = source.match(/<div data-app-surface="workspace" className="([^"]+)">/)?.[1].split(/\s+/);
  for (const token of ["h-full", "w-full", "overflow-hidden", "bg-transparent"]) {
    assert.ok(classes?.includes(token), token);
  }
  assert.doesNotMatch(source, /<div className="h-full w-full overflow-hidden bg-white">/);
});
