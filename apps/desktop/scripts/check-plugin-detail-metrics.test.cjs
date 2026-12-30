const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");

const source = readFileSync(
  join(__dirname, "..", "src", "components", "PluginsViewReal.tsx"),
  "utf8",
);

test("plugin detail metrics use six responsive cards at desktop width", () => {
  assert.match(source, /grid-cols-\[repeat\(auto-fit,minmax\(min\(128px,100%\),1fr\)\)\] gap-2\.5/);
  for (const label of ["skills", "mcp", "hooks", "commands", "apps", "styles"]) {
    assert.ok(source.includes(`Metric label={t("plugins.metrics.${label}")}`));
  }
  assert.match(source, /h-\[76px\] min-w-0 rounded-\[14px\]/);
});

test("plugin detail uses one state switch and compact contribution tags", () => {
  assert.match(source, /checked=\{plugin\.enabled\}[\s\S]*?aria-label=\{t\("plugins\.pluginToggle", \{name: plugin\.display_name\}\)\}/);
  assert.match(source, /<div className="flex flex-wrap gap-2">[\s\S]*?inline-flex items-center gap-2 rounded-full border/);
  assert.doesNotMatch(source, /contributionDetails\(/);
  assert.doesNotMatch(source, /<Button\s+onClick=\{onRemove\}/);
  assert.match(source, /plugin\.origin === "personal" && \([\s\S]*?<DropdownMenuItem className="text-red-600" onSelect=\{onRemove\}>\s*\{t\("plugins\.uninstall"\)\}/);
});

test("plugin list and detail preserve the configured workspace background", () => {
  const classes = source.match(/<div data-app-surface="workspace" className="([^"]+)">/)?.[1].split(/\s+/);
  for (const token of ["h-full", "w-full", "overflow-hidden", "bg-transparent"]) {
    assert.ok(classes?.includes(token), token);
  }
  assert.doesNotMatch(source, /<div className="h-full w-full overflow-hidden bg-white">/);
});
