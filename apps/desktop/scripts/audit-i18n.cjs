const fs = require("node:fs");
const path = require("node:path");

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
  for (const file of walk(sourceRoot)) {
    const lines = fs.readFileSync(file, "utf8").split(/\r?\n/);
    lines.forEach((line, index) => {
      const withoutComments = line.replace(/\/\/.*$/, "");
      const trimmed = withoutComments.trim();
      if (!/[\u3400-\u9fff]/.test(withoutComments)) return;
      if (/^(?:\/\*|\*|\*\/)/.test(trimmed)) return;
      if (/locales[\\/]/.test(file) || /(?:\.test\.|__tests__)/.test(file)) return;
      results.push({ file: path.relative(desktopRoot, file), line: index + 1, text: trimmed });
    });
  }
  return results;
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

const missing = report.filter(item => item.missing.length || item.placeholderMismatches.length);
if (missing.length) {
  console.log("\nSchema or placeholder findings");
  for (const item of missing) {
    if (item.missing.length) console.log(`${item.language} missing: ${item.missing.join(", ")}`);
    if (item.placeholderMismatches.length) console.log(`${item.language} placeholder mismatch: ${item.placeholderMismatches.join(", ")}`);
  }
}

const hardcoded = hardcodedUiLines();
console.log(`\nHardcoded Chinese UI candidates: ${hardcoded.length}`);
for (const item of hardcoded.slice(0, 80)) console.log(`${item.file}:${item.line} ${item.text}`);
if (hardcoded.length > 80) console.log(`... ${hardcoded.length - 80} more. Use this report to migrate by page.`);

if (process.argv.includes("--strict") && missing.length) process.exitCode = 1;
