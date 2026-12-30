// Isolated TypeScript fixtures don't run the desktop bootstrap. Use real
// resources and interpolation even when the fixture invokes hooks directly.
const { createInstance } = require("i18next");

function testI18n(language = "zh") {
  const i18n = createInstance();
  i18n.init({
    lng: language, fallbackLng: false, initAsync: false,
    resources: { [language]: { translation: require(`../src/locales/${language}.json`) } },
    interpolation: { escapeValue: false },
  });
  const t = i18n.getFixedT(language);
  return { __esModule: true, default: i18n, useTranslation: () => ({ t, i18n }), t };
}

// Return to the initial language before the fixture continues with its other interactions.
const browserLanguages = require("node:fs").readdirSync(require("node:path").join(__dirname, "../src/locales"))
  .filter(file => file.endsWith(".json") && file !== "zh.json")
  .map(file => file.slice(0, -5))
  .concat("zh");

module.exports = { ...testI18n(), testI18n, browserLanguages };
