const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const localeRoot = path.resolve(__dirname, "../src/locales");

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

function loadLocales() {
  return Object.fromEntries(fs.readdirSync(localeRoot)
    .filter(file => file.endsWith(".json"))
    .map(file => [file.slice(0, -5), flatten(JSON.parse(fs.readFileSync(path.join(localeRoot, file), "utf8")))]));
}

function placeholders(value) {
  if (typeof value !== "string") return [];
  return [...value.matchAll(/{{\s*([\w.-]+)\s*}}/g)]
    .map(match => match[1])
    .sort();
}

test("every shipped locale covers the Chinese and English key schema", () => {
  const locales = loadLocales();
  const canonicalKeys = new Set([
    ...Object.keys(locales.en),
    ...Object.keys(locales.zh),
  ]);

  for (const [language, messages] of Object.entries(locales)) {
    const missing = [...canonicalKeys].filter(key => !(key in messages));
    assert.deepEqual(missing, [], `${language}: missing locale keys`);
  }
});

test("locale interpolation placeholders stay compatible with the base message", () => {
  const locales = loadLocales();
  const base = { ...locales.en, ...locales.zh };

  for (const [language, messages] of Object.entries(locales)) {
    for (const [key, value] of Object.entries(base)) {
      assert.deepEqual(
        placeholders(messages[key]),
        placeholders(value),
        `${language}: placeholder mismatch for ${key}`,
      );
    }
  }
});
