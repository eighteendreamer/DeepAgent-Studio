const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const ts = require("typescript");

const sourceRoot = path.resolve(__dirname, "../src");

function sourceFiles(directory) {
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const entryPath = path.join(directory, entry.name);
    return entry.isDirectory() ? sourceFiles(entryPath) : entry.name.endsWith(".tsx") ? [entryPath] : [];
  });
}

test("visible hover information does not use native title tooltips", () => {
  const offenders = [];
  for (const file of sourceFiles(sourceRoot)) {
    const source = fs.readFileSync(file, "utf8");
    const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
    function visit(node) {
      if (ts.isJsxOpeningElement(node) || ts.isJsxSelfClosingElement(node)) {
        const tag = node.tagName.getText(ast);
        if (tag === "title") offenders.push(`${path.relative(sourceRoot, file)}:${ast.getLineAndCharacterOfPosition(node.getStart()).line + 1}:svg-title`);
        if (/^[a-z]/.test(tag) && tag !== "iframe" && node.attributes.properties.some(
          (attribute) => ts.isJsxAttribute(attribute) && attribute.name.text === "title",
        )) offenders.push(`${path.relative(sourceRoot, file)}:${ast.getLineAndCharacterOfPosition(node.getStart()).line + 1}:${tag}`);
      }
      ts.forEachChild(node, visit);
    }
    visit(ast);
  }
  assert.deepEqual(offenders, []);
});

test("web search priority handle uses an accessible shadcn button without a title tooltip", () => {
  const settings = fs.readFileSync(
    path.join(sourceRoot, "components/settings/ConfigSettings.tsx"),
    "utf8",
  );
  assert.match(settings, /<ReorderableList\b[^]*?handleLabel=.*advancedConfig\.drag/);
  const list = fs.readFileSync(path.join(sourceRoot, "components/arc/reorderable-list/reorderable-list.tsx"), "utf8");
  const handle = list.match(/<Button\b(?=[^>]*\bdraggable)[\s\S]*?<\/Button>/);
  assert.ok(handle, "priority handle must use the shared shadcn Button");
  assert.match(handle[0], /aria-label=/);
  assert.doesNotMatch(handle[0], /\btitle=/);
  const section = settings.split("{/* Section: unified direct web_search engines */}")[1]
    .split("{/* Section: 技能")[0];
  assert.doesNotMatch(section, /<(?:input|button|select)\b/,
    "new search controls must reuse shadcn components");
  assert.match(settings, /import\s*\{\s*ToggleSwitch\s*\}\s*from\s*["']\.\.\/ui\/ToggleSwitch["']/);
  assert.match(section, /<ToggleSwitch\b[^>]*\bchecked=\{engine\.enabled\}[^>]*\baria-label=\{t\("advancedConfig\.toggle"/,
    "each engine must use the shared switch with its live state and translated label");
});

test("the shared engine switch renders switch semantics in its actual child component", () => {
  const React = require("react");
  const {renderToStaticMarkup} = require("react-dom/server");
  const {loadTypeScript} = require("./audit-workflow-contract.cjs");
  const {ToggleSwitch} = loadTypeScript("../src/components/ui/ToggleSwitch.tsx", {
    "../shadcn/utils": {cn: (...values) => values.filter(Boolean).join(" ")},
    "./HoverInfo": {HoverInfo: ({children}) => children}, "./motion": {MOTION:{standard:""}},
  });
  for (const checked of [false,true]) {
    const html=renderToStaticMarkup(React.createElement(ToggleSwitch,{checked,onChange(){},"aria-label":"Search engine"}));
    assert.match(html,/role="switch"/);
    assert.ok(html.includes(`aria-checked="${checked}"`));
    assert.doesNotMatch(html,/\btitle=/);
  }
});

test("shared Hover Card uses the requested shadcn Base UI primitive", () => {
  const card = fs.readFileSync(path.join(sourceRoot, "components/shadcn/hover-card.tsx"), "utf8");
  assert.match(card, /@base-ui\/react\/preview-card/);
  assert.doesNotMatch(card, /@radix-ui\/react-hover-card/);
  assert.match(card, /side\s*=\s*"bottom"/);

  const info = fs.readFileSync(path.join(sourceRoot, "components/ui/HoverInfo.tsx"), "utf8");
  assert.doesNotMatch(info, /side\s*=\s*"top"/);
});
