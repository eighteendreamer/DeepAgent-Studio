const fs = require("node:fs");
const path = require("node:path");
const ts = require("typescript");

const desktopRoot = path.resolve(__dirname, "..");
const localeRoot = path.join(desktopRoot, "src", "locales");
const sourceRoot = path.join(desktopRoot, "src", "components");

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

function hardcodedUiLines() {
  const results = [];
  let excluded = 0;
  const nonUiFiles = [
    /composerActivityMock\.ts$/,
    /conversationModePreview\.ts$/,
    /mobileDebugTypes\.ts$/,
    /recordingFailure\.ts$/,
    /remote[\\/]sshError\.ts$/,
    /settings[\\/]appearancePreferences\.ts$/,
  ];
  const isNonUiCandidate = (file, text) => nonUiFiles.some(pattern => pattern.test(file)) ||
    /AskUserQuestionCard\.tsx$/.test(file) && /RECOMMENDED_MARKER|includes\("多选"\)/.test(text) ||
    /ChatView\.tsx$/.test(file) && /OFFICE_FIELD_LABELS|fields\.get|filter\(\(\[label\]\)/.test(text) ||
    /ModelFamilyIcon\.tsx$/.test(file) ||
    /OnboardingWizard\.tsx$/.test(file) ||
    /RecordingPlugin\.tsx$/.test(file) && /<office-context>|类型: 录音转写|内容:/.test(text);
  for (const file of walk(sourceRoot)) {
    const lines = fs.readFileSync(file, "utf8").split(/\r?\n/);
    lines.forEach((line, index) => {
      const withoutComments = line
        .replace(/\{\/\*.*?\*\/\}/g, "")
        .replace(/\/\/.*$/, "");
      const trimmed = withoutComments.trim();
      if (!/[\u3400-\u9fff]/.test(withoutComments)) return;
      if (/^(?:\/\*|\*|\*\/)/.test(trimmed)) return;
      if (/locales[\\/]/.test(file) || /(?:\.test\.|__tests__)/.test(file)) return;
      if (isNonUiCandidate(file, trimmed)) {
        excluded++;
        return;
      }
      results.push({ file: path.relative(desktopRoot, file), line: index + 1, text: trimmed });
    });
  }
  return { results, excluded };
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
function missingReferences() {
  const findings = new Map();
  for (const file of walk(path.join(desktopRoot, "src"))) {
    const source = fs.readFileSync(file, "utf8");
    if (!source.includes("t(")) continue;
    const ast = ts.createSourceFile(file, source, ts.ScriptTarget.Latest);
    function check(argument) {
      if (ts.isConditionalExpression(argument)) {
        check(argument.whenTrue);
        check(argument.whenFalse);
      } else if (ts.isStringLiteralLike(argument)) {
        const key = argument.text;
        if (baseKeys.has(key) || baseKeys.has(key + "_other")) return;
        const line = ast.getLineAndCharacterOfPosition(argument.getStart(ast)).line + 1;
        findings.set(key, `${path.relative(desktopRoot, file)}:${line}`);
      }
    }
    function visit(node) {
      if (ts.isCallExpression(node) && node.arguments.length &&
          (ts.isIdentifier(node.expression) && node.expression.text === "t" ||
           ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === "t")) {
        check(node.arguments[0]);
      }
      ts.forEachChild(node, visit);
    }
    visit(ast);
  }
  return findings;
}

const references = missingReferences();
console.log(`Missing literal translation keys: ${references.size}`);
for (const [key, location] of references) console.log(`${location} ${key}`);

const hardcodedReport = hardcodedUiLines();
const hardcoded = hardcodedReport.results;
console.log(`\nHardcoded Chinese UI candidates: ${hardcoded.length}`);
console.log(`Non-UI Chinese strings excluded: ${hardcodedReport.excluded}`);
for (const item of process.argv.includes("--all") ? hardcoded : hardcoded.slice(0, 80)) console.log(`${item.file}:${item.line} ${item.text}`);
if (hardcoded.length > 80 && !process.argv.includes("--all")) console.log(`... ${hardcoded.length - 80} more. Run with --all to see all locations.`);

if (process.argv.includes("--strict") && (missing.length || references.size)) process.exitCode = 1;
