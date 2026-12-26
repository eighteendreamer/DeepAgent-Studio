const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const root = path.resolve(__dirname, "..");
const read = file => fs.readFileSync(path.join(root, file), "utf8");

test("language is resolved before the first React render", () => {
  const main = read("src/main.tsx");
  assert.match(main, /initializeAppLanguage\(\)/);
  assert.match(main, /\.finally\(\(\) => \{/);
  assert.ok(main.indexOf("initializeAppLanguage()") < main.indexOf("root.render("));
});

test("startup language detection has no database dependency and supports offline fallback", () => {
  const i18n = read("src/i18n.ts");
  assert.match(i18n, /navigator\.languages/);
  assert.match(i18n, /detect_ip_locale/);
  assert.match(i18n, /FALLBACK_LANGUAGE/);
  assert.doesNotMatch(i18n.slice(i18n.indexOf("initializeAppLanguage")), /getSettings|database/);
});

test("manual language selection is never overwritten by automatic detection", () => {
  const i18n = read("src/i18n.ts");
  const settings = read("src/components/settings/GeneralSettings.tsx");
  const onboarding = read("src/components/OnboardingWizard.tsx");
  assert.match(i18n, /APP_LANGUAGE_MODE_KEY/);
  assert.match(i18n, /stored\.manual \? stored\.language/);
  assert.match(settings, /appLanguageMode.*manual/);
  assert.match(onboarding, /appLanguageMode.*manual/);
});
