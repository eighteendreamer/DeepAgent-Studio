const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const ts = require("typescript");
const vm = require("node:vm");

const sourceRoot = path.resolve(__dirname, "../src");
const formatPath = path.join(sourceRoot, "components/chat-timeline/format.ts");
const USD = "$";

function sourceFiles(directory) {
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const entryPath = path.join(directory, entry.name);
    if (entry.isDirectory()) return sourceFiles(entryPath);
    return /\.(ts|tsx)$/.test(entry.name) ? [entryPath] : [];
  });
}

// format.ts is dependency-free, so the shipped implementation can be executed
// directly instead of asserting on its source text.
function loadFormatters() {
  const { outputText } = ts.transpileModule(fs.readFileSync(formatPath, "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020 },
  });
  const module = { exports: {} };
  new Function("exports", "module", outputText)(module.exports, module);
  return module.exports;
}

const { formatTokens, formatUsd } = loadFormatters();

test("fast rolling counters retain digit motion without blur or changing digit widths", () => {
  const module = { exports: {} };
  const motion = new Proxy({}, { get: (_, tag) => `motion-${tag}` });
  const dependencies = {
    react: { forwardRef: fn => fn, useState: initial => [initial, () => {}] },
    "framer-motion": { motion, AnimatePresence: "presence", useReducedMotion: () => false },
    "../motion-tokens": { motionTokens: { blur: { subtle: 2 } } },
    "./input.module.css": { default: { column: "column" } },
  };
  vm.runInNewContext(ts.transpileModule(fs.readFileSync(path.join(sourceRoot, "components/arc/input/input.tsx"), "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2020, jsx: ts.JsxEmit.ReactJSX },
  }).outputText, { module, exports: module.exports, require: name => dependencies[name] ?? require(name) });
  for (const word of ["999", "1,000", "12,345"]) {
    const tree = module.exports.RollingNumber({ word, fast: true });
    const columns = tree.props.children;
    assert.equal(columns.length, word.length);
    for (let index = 0; index < columns.length; index++) {
      const column = columns[index];
      const digit = column.props.children.props.children;
      for (const state of Object.values(digit.props.variants)) {
        const value = typeof state === "function" ? state(1) : state;
        assert.ok(!value.filter || value.filter === "none" || value.filter === "blur(0px)", "fast counters must never blur");
      }
      assert.notEqual(digit.props.variants.enter(1).y, 0, "keep the rolling motion");
      if (/\d/.test(word[index])) assert.equal(column.props.animate.width, "1ch", "digit widths must be fixed");
    }
  }
});

test("token counts keep one decimal at every magnitude", () => {
  assert.equal(formatTokens(999), "999");
  assert.equal(formatTokens(1000), "1k");
  // The per-turn footer used to print `16k` here while the totals bar printed
  // `15.8k` for the same number.
  assert.equal(formatTokens(15843), "15.8k");
  assert.equal(formatTokens(16000), "16k");
  assert.equal(formatTokens(999499), "999.5k");
  assert.equal(formatTokens(999500), "1M");
  assert.equal(formatTokens(1500000), "1.5M");
  assert.equal(formatTokens(-5), "0");
});

test("money keeps tiered precision", () => {
  assert.equal(formatUsd(0), `${USD}0.00`);
  // The totals bar used to truncate this to ¥0.0012.
  assert.equal(formatUsd(0.001203), `${USD}0.001203`);
  assert.equal(formatUsd(0.5), `${USD}0.5000`);
  assert.equal(formatUsd(93.7), `${USD}93.70`);
});

test("token and money formatting exist in exactly one place", () => {
  const offenders = [];
  for (const file of sourceFiles(sourceRoot)) {
    if (file === formatPath) continue;
    const text = fs.readFileSync(file, "utf8");
    if (/function\s+formatTokens\b|const\s+formatTokens\s*=/.test(text)) {
      offenders.push(`${path.relative(sourceRoot, file)}:formatTokens`);
    }
    if (/function\s+formatUsd\b|const\s+formatUsd\s*=/.test(text)) {
      offenders.push(`${path.relative(sourceRoot, file)}:formatUsd`);
    }
  }
  assert.deepEqual(offenders, []);
});
