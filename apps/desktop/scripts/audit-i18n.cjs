const fs = require("node:fs");
const path = require("node:path");
const ts = require("typescript");

const desktopRoot = path.resolve(__dirname, "..");
const localeRoot = path.join(desktopRoot, "src", "locales");
const sourceRoot = path.join(desktopRoot, "src");

function flatten(value, prefix = "", output = {}) {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    for (const [key, child] of Object.entries(value)) {
      flatten(child, prefix ? `${prefix}.${key}` : key, output);
    }
  } else {
    output[prefix] = value;
  }
  return output;
}

function placeholders(value) {
  if (typeof value !== "string") return [];
  return [...value.matchAll(/{{\s*([\w.-]+)\s*}}/g)].map(match => match[1]).sort();
}

function readLocales() {
  return Object.fromEntries(fs.readdirSync(localeRoot)
    .filter(file => file.endsWith(".json"))
    .map(file => [file.slice(0, -5), flatten(JSON.parse(fs.readFileSync(path.join(localeRoot, file), "utf8")))]));
}

function walk(directory) {
  const files = [];
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const target = path.join(directory, entry.name);
    if (entry.isDirectory()) files.push(...walk(target));
    else if (/\.(?:tsx?|jsx?)$/.test(entry.name)) files.push(target);
  }
  return files;
}

// Only exclude known fixtures, language names and markers used to read existing data.
function isNonUiCandidate(file, text) {
  return /(?:composerActivityMock|conversationModePreview)\.ts$/.test(file) ||
    /AskUserQuestionCard\.tsx$/.test(file) && /RECOMMENDED_MARKER|includes\("多选"\)/.test(text) ||
    /ChatView\.tsx$/.test(file) && /OFFICE_FIELD_LABELS|OFFICE_TRANSCRIPT|fields\.get/.test(text) ||
    /OnboardingWizard\.tsx$/.test(file) && /id: "(?:zh|zh-TW|zh-HK|ja)", label:/.test(text) ||
    /RecordingPlugin\.tsx$/.test(file) && /<office-context>|类型: 录音转写|内容:/.test(text);
}

const locales = readLocales();
const baseKeys = new Set([...Object.keys(locales.en ?? {}), ...Object.keys(locales.zh ?? {})]);
const en = locales.en ?? {};
const zh = locales.zh ?? {};
const report = [];

for (const [language, messages] of Object.entries(locales)) {
  const missing = [...baseKeys].filter(key => !(key in messages));
  const extra = Object.keys(messages).filter(key => !baseKeys.has(key));
  const sameAsEnglish = Object.keys(messages).filter(key => key in en && messages[key] === en[key]).length;
  const sameAsChinese = Object.keys(messages).filter(key => key in zh && messages[key] === zh[key]).length;
  const placeholderMismatches = [...baseKeys].filter(key => placeholders(messages[key]).join("\0") !== placeholders((zh[key] ?? en[key])).join("\0"));
  report.push({ language, keys: Object.keys(messages).length, missing, extra, sameAsEnglish, sameAsChinese, placeholderMismatches });
}

console.log("i18n locale audit");
console.log("=================");
console.table(report.map(item => ({
  language: item.language,
  keys: item.keys,
  missing: item.missing.length,
  extra: item.extra.length,
  sameAsEnglish: item.sameAsEnglish,
  sameAsChinese: item.sameAsChinese,
  placeholderMismatches: item.placeholderMismatches.length,
})));

// Separate English copies in the shipped bundles from strings embedded in UI code.
// Identical names (Git, MCP, etc.) alone are not evidence of a missing translation.
const otherLanguages = Object.keys(locales).filter(language => language !== "en" && !language.startsWith("zh"));
const bilingual = [...baseKeys].filter(key => typeof en[key] === "string" && en[key] !== zh[key] &&
  otherLanguages.every(language => locales[language][key] === en[key]));
console.log(`English reused in every non-Chinese translation: ${bilingual.length}`);
if (process.argv.includes("--all")) {
  for (const key of bilingual) console.log(`  ${key}`);
}

const missing = report.filter(item => item.missing.length || item.placeholderMismatches.length);
if (missing.length) {
  console.log("\nSchema or placeholder findings");
  for (const item of missing) {
    if (item.missing.length) console.log(`${item.language} missing: ${item.missing.join(", ")}`);
    if (item.placeholderMismatches.length) console.log(`${item.language} placeholder mismatch: ${item.placeholderMismatches.join(", ")}`);
  }
}

// A missing key can be absent from every language, so comparing bundles alone
// cannot detect it. Inspect literal branches only, leaving dynamic ids alone.
function auditSources() {
  const hardcoded = [];
  let excluded = 0;
  const findings = new Map();
  for (const file of walk(sourceRoot)) {
    const source = fs.readFileSync(file, "utf8");
    if (/(?:\.test\.|__tests__)/.test(file)) continue;
    if (!source.includes("t(") && !source.includes("i18nKey") && !/\p{Script=Han}/u.test(source)) continue;
    const lines = source.split(/\r?\n/);
    const candidates = new Set();
    const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest);
    function check(argument, returnObjects = false) {
      if (ts.isConditionalExpression(argument)) {
        check(argument.whenTrue, returnObjects);
        check(argument.whenFalse, returnObjects);
      } else if (ts.isStringLiteralLike(argument)) {
        const key = argument.text;
        if (baseKeys.has(key) || baseKeys.has(key + "_other")) return;
        if (returnObjects && [...baseKeys].some(child => child.startsWith(key + "."))) return;
        const line = ast.getLineAndCharacterOfPosition(argument.getStart(ast)).line + 1;
        findings.set(key, `${path.relative(desktopRoot, file)}:${line}`);
      }
    }
    function visit(node) {
      // Inspect literal text only. A line-based scan misses URLs and counts comments and regexes.
      if ((ts.isStringLiteralLike(node) || ts.isTemplateLiteralToken(node) || ts.isJsxText(node)) &&
          /\p{Script=Han}/u.test(node.text)) {
        const start = ast.getLineAndCharacterOfPosition(node.getStart(ast)).line;
        const end = ast.getLineAndCharacterOfPosition(node.end).line;
        for (let i = start; i <= end; i++) {
          if (/\p{Script=Han}/u.test(lines[i])) candidates.add(i);
        }
      }
      if (ts.isJsxAttribute(node) && node.name.getText(ast) === "i18nKey" && node.initializer) {
        check(ts.isJsxExpression(node.initializer) ? node.initializer.expression ?? node.initializer : node.initializer);
      }
      if (ts.isCallExpression(node) && node.arguments.length &&
          (ts.isIdentifier(node.expression) && node.expression.text === "t" ||
           ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === "t")) {
        const options = node.arguments[1];
        const returnObjects = options && ts.isObjectLiteralExpression(options) &&
          options.properties.some(prop => ts.isPropertyAssignment(prop) &&
            prop.name.getText(ast) === "returnObjects" && prop.initializer.kind === ts.SyntaxKind.TrueKeyword);
        check(node.arguments[0], returnObjects);
      }
      ts.forEachChild(node, visit);
    }
    visit(ast);
    for (const index of candidates) {
      const text = lines[index].trim();
      if (isNonUiCandidate(file, text)) excluded++;
      else hardcoded.push({ file: path.relative(desktopRoot, file), line: index + 1, text });
    }
  }
  return { references: findings, hardcoded, excluded };
}

const { references, hardcoded, excluded } = auditSources();
console.log(`Missing literal translation keys: ${references.size}`);
for (const [key, location] of references) console.log(`${location} ${key}`);

console.log(`\nHardcoded Chinese UI candidates: ${hardcoded.length}`);
const byArea = new Map();
for (const { file } of hardcoded) {
  const parts = file.split(path.sep);
  const area = parts.length > 2 ? parts[1] : "(src root)";
  byArea.set(area, (byArea.get(area) ?? 0) + 1);
}
console.log("Candidates by directory:", Object.fromEntries(byArea));
console.log(`Non-UI Chinese strings excluded: ${excluded}`);
for (const item of process.argv.includes("--all") ? hardcoded : hardcoded.slice(0, 80)) console.log(`${item.file}:${item.line} ${item.text}`);
if (hardcoded.length > 80 && !process.argv.includes("--all")) console.log(`... ${hardcoded.length - 80} more. Run with --all to see all locations.`);

if (process.argv.includes("--strict") && (missing.length || references.size)) process.exitCode = 1;
